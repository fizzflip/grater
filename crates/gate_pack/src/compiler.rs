//! Pack compilation orchestration (`content_repo/` -> `content.db` + `assets.bin`).

use anyhow::{Context, Result, bail};
use gate_domain::{
    AnswerSpec, AstBlock, InlineNode, QuestionType, SyllabusFile, now_ms, parse_official_answer,
    split_question_md,
};
use gate_storage::{CONTENT_SCHEMA_VERSION, StorageEngine};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::str::FromStr;

use crate::assets::{
    AssetMode, PackOptions, PreparedAsset, RemoveOnDrop, load_keep_color_shas, prepare_asset,
};
use crate::cards::{cards_source_sha256, compile_concept_cards};
use crate::dag::validate_syllabus_dag;
use crate::manifest::{AssetMeta, PackManifest, PackReport, sha256_file, verify_source_hashes};
use crate::markdown_ast::compile_blocks;

const OCR_FTS_FILE: &str = "ocr_fts_tokens.json";

#[derive(serde::Deserialize)]
struct OcrFtsFile {
    schema_ver: u32,
    tokens_by_question: HashMap<String, String>,
}

/// Optional gate-pyq-derived OCR token overlay appended strictly to `search_fts.body`
/// (never altering WebP prompts or collapsible question transcripts).
pub(crate) fn load_ocr_fts_tokens(
    repo: &Path,
    valid_qids: &HashSet<&str>,
) -> Result<(HashMap<String, String>, Option<String>)> {
    let path = repo.join(OCR_FTS_FILE);
    if !path.is_file() {
        return Ok((HashMap::new(), None));
    }
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let parsed: OcrFtsFile =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?;
    if parsed.schema_ver != 1 {
        bail!(
            "unsupported {OCR_FTS_FILE} schema_ver {}",
            parsed.schema_ver
        );
    }
    for qid in parsed.tokens_by_question.keys() {
        if !valid_qids.contains(qid.as_str()) {
            bail!("{OCR_FTS_FILE}: unknown question id {qid}");
        }
    }
    let sha = hex::encode(Sha256::digest(&bytes));
    Ok((parsed.tokens_by_question, Some(sha)))
}

pub fn build_pack(repo: &Path, out_db: &Path) -> Result<PackReport> {
    build_pack_with_options(repo, out_db, &PackOptions::default())
}

/// Compile `content_repo/` with explicit [`PackOptions`].
pub fn build_pack_with_options(
    repo: &Path,
    out_db: &Path,
    opts: &PackOptions,
) -> Result<PackReport> {
    let gate_pyq = repo
        .parent()
        .context("content_repo has no parent directory")?
        .join("gate-pyq");
    build_pack_with_gate_pyq_and_options(repo, &gate_pyq, out_db, opts)
}

/// Same as [`build_pack`] with an explicit read-only upstream fixture path.
pub fn build_pack_with_gate_pyq(repo: &Path, gate_pyq: &Path, out_db: &Path) -> Result<PackReport> {
    build_pack_with_gate_pyq_and_options(repo, gate_pyq, out_db, &PackOptions::default())
}

/// Same as [`build_pack_with_gate_pyq`] with explicit [`PackOptions`].
pub fn build_pack_with_gate_pyq_and_options(
    repo: &Path,
    gate_pyq: &Path,
    out_db: &Path,
    opts: &PackOptions,
) -> Result<PackReport> {
    let syllabus_raw =
        std::fs::read_to_string(repo.join("syllabus.yaml")).context("reading syllabus.yaml")?;
    let syllabus: SyllabusFile = serde_saphyr::from_str(&syllabus_raw)?;
    let (topic_count, _) = validate_syllabus_dag(&syllabus)?;
    let valid_topics: HashSet<&str> = syllabus.topics.iter().map(|t| t.id.as_str()).collect();

    let manifest_raw = std::fs::read_to_string(repo.join("manifest.json"))
        .context("reading content_repo/manifest.json")?;
    let manifest: PackManifest = serde_json::from_str(&manifest_raw)?;
    if manifest.schema_ver != 1 {
        bail!("unsupported manifest schema_ver {}", manifest.schema_ver);
    }
    verify_source_hashes(repo, gate_pyq, &manifest.source)?;
    if manifest.questions.len() != manifest.counts.questions
        || manifest.assets.len() != manifest.counts.assets_unique
    {
        bail!("manifest counts disagree with arrays");
    }

    let crop_dir = gate_pyq.join("site-assets/q");
    if let Some(parent) = out_db.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_db = out_db.with_extension("db.tmp");
    if tmp_db.exists() {
        std::fs::remove_file(&tmp_db)?;
    }
    let mut tmp_db_guard = RemoveOnDrop::new(tmp_db.clone());
    let out_assets = out_db.with_file_name("assets.bin");
    let tmp_assets = out_db.with_file_name("assets.bin.tmp");
    if tmp_assets.exists() {
        std::fs::remove_file(&tmp_assets)?;
    }
    let mut tmp_assets_guard = RemoveOnDrop::new(tmp_assets.clone());
    let keep_color_shas =
        load_keep_color_shas(opts.keep_color_file.as_deref(), &manifest.questions)?;
    let transform_profile = opts.transform_profile_id();
    let profile = opts.profile_id();
    let built_at_ms = now_ms();
    let q_ver = manifest
        .source
        .get("questions_sha256")
        .and_then(|s| s.as_deref())
        .unwrap_or("unknown");
    let valid_qids: HashSet<&str> = manifest.questions.iter().map(|q| q.id.as_str()).collect();
    let (ocr_fts_tokens, ocr_fts_sha) = load_ocr_fts_tokens(repo, &valid_qids)?;
    let cards_sha = cards_source_sha256(repo)?;
    let content_ver = if cards_sha.is_some() || ocr_fts_sha.is_some() {
        let mut h = Sha256::new();
        h.update(q_ver.as_bytes());
        if let Some(ref csha) = cards_sha {
            h.update(b":cards:");
            h.update(csha.as_bytes());
        }
        if let Some(ref osha) = ocr_fts_sha {
            h.update(b":ocr_fts:");
            h.update(osha.as_bytes());
        }
        hex::encode(h.finalize())[..12].to_string()
    } else {
        q_ver.get(..12).unwrap_or(q_ver).to_string()
    };
    let mut conn =
        StorageEngine::create_content_db(&tmp_db, "gate_cs_2027", &content_ver, built_at_ms)?;

    let (
        prereq_inserts,
        asset_inserts,
        question_inserts,
        fts_inserts,
        card_inserts,
        assets_bin_bytes,
        assets_bin_sha256,
    ) = {
        let tx = conn.transaction()?;

        let mut prereq_inserts = 0usize;
        for t in &syllabus.topics {
            tx.execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    t.id,
                    t.domain,
                    t.title.as_deref().unwrap_or(&t.id),
                    t.weight,
                    i64::from(t.mins),
                    i64::from(t.deprecated_2027)
                ],
            )?;
        }
        for t in &syllabus.topics {
            for p in &t.prereqs {
                tx.execute(
                    "INSERT INTO topic_prereqs (topic_id, prereq_id, strength) VALUES (?1, ?2, 1.0)",
                    params![t.id, p],
                )?;
                prereq_inserts += 1;
            }
        }

        let entries: Vec<(&String, &AssetMeta)> = manifest.assets.iter().collect();
        let worker_count = if opts.asset_mode != AssetMode::Raw {
            std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(4)
                .min(entries.len().max(1))
        } else {
            1
        };

        let mut assets_writer =
            BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp_assets)?);
        let mut assets_hasher = Sha256::new();
        let mut asset_offset = 0u64;
        let mut asset_inserts = 0usize;
        let chunk_size = (worker_count * 4).max(1);
        for batch in entries.chunks(chunk_size) {
            let prepared: Vec<Result<PreparedAsset<'_>>> = if worker_count > 1 {
                std::thread::scope(|s| {
                    let handles: Vec<_> = batch
                        .iter()
                        .map(|&(sha, meta)| {
                            let crop_dir = crop_dir.as_path();
                            let transform_profile = transform_profile.as_str();
                            let keep_color_shas = &keep_color_shas;
                            s.spawn(move || {
                                prepare_asset(
                                    crop_dir,
                                    sha,
                                    meta,
                                    opts,
                                    transform_profile,
                                    keep_color_shas,
                                )
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_else(|_| bail!("asset worker panicked")))
                        .collect()
                })
            } else {
                batch
                    .iter()
                    .map(|&(sha, meta)| {
                        prepare_asset(
                            &crop_dir,
                            sha,
                            meta,
                            opts,
                            &transform_profile,
                            &keep_color_shas,
                        )
                    })
                    .collect()
            };

            for item in prepared {
                let (sha, mime, enc, stored) = item?;
                let byte_len = stored.len() as u64;
                if byte_len == 0 {
                    bail!("asset {sha} produced empty payload");
                }
                assets_writer.write_all(&stored)?;
                assets_hasher.update(&stored);
                tx.execute(
                    "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        sha,
                        mime,
                        enc,
                        i64::try_from(asset_offset).context("assets.bin offset exceeds i64")?,
                        i64::try_from(byte_len).context("asset length exceeds i64")?,
                    ],
                )?;
                asset_offset += byte_len;
                asset_inserts += 1;
            }
        }
        assets_writer.flush()?;
        assets_writer.get_ref().sync_all()?;
        drop(assets_writer);
        let assets_bin_bytes = asset_offset;
        let assets_bin_sha256 = hex::encode(assets_hasher.finalize());

        let mut question_inserts = 0usize;
        let mut fts_inserts = 0usize;
        let mut gradeable_count = 0usize;
        let mut deprecated_count = 0usize;
        for q in &manifest.questions {
            if !valid_topics.contains(q.topic_id.as_str()) {
                bail!("{}: unknown topic_id {}", q.id, q.topic_id);
            }
            if let Some(ref rep) = q.repeat_of {
                if rep == &q.id {
                    bail!("{}: repeat_of references itself", q.id);
                }
                if !valid_qids.contains(rep.as_str()) {
                    bail!("{}: repeat_of target {} not in manifest", q.id, rep);
                }
            }
            for sha in &q.crops {
                if !manifest.assets.contains_key(sha) {
                    bail!("{}: unresolved crop asset {}", q.id, sha);
                }
            }
            let answer_json = if let Some(val) = &q.answer {
                let parsed: AnswerSpec = serde_json::from_value(val.clone())
                    .with_context(|| format!("{}: invalid answer spec", q.id))?;
                if let Some(raw) = q.answer_raw.as_deref()
                    && !gate_domain::is_mta(raw)
                {
                    let q_type = QuestionType::from_str(&q.q_type).map_err(|_| {
                        anyhow::anyhow!("{}: official answer on q_type {}", q.id, q.q_type)
                    })?;
                    let from_rust = parse_official_answer(q_type, raw)?;
                    if from_rust != parsed {
                        bail!("{}: AnswerSpec parity mismatch", q.id);
                    }
                } else if q.gradeable {
                    bail!("{}: gradeable lacks non-MTA answer_raw", q.id);
                }
                Some(serde_json::to_string(&parsed)?)
            } else {
                if q.gradeable {
                    bail!("{}: gradeable question has no answer", q.id);
                }
                None
            };

            if q.gradeable
                && (q.answer_source != "OFFICIAL"
                    || q.deprecated_2027
                    || !matches!(q.marks, Some(1) | Some(2)))
            {
                bail!("{}: violates gradeable invariant", q.id);
            }
            if !q.neg_marks.is_finite() || q.neg_marks > 0.0 {
                bail!("{}: invalid neg_marks {}", q.id, q.neg_marks);
            }

            let md = std::fs::read_to_string(repo.join(&q.md_path))
                .with_context(|| format!("reading {}", q.md_path))?;
            let (prompt, solution) = split_question_md(&md)?;
            let mut prompt_ast: Vec<AstBlock> = q
                .crops
                .iter()
                .map(|sha| AstBlock::AssetImage {
                    asset_id: sha.clone(),
                    alt: q.source_label.clone(),
                })
                .collect();
            prompt_ast.push(AstBlock::Paragraph {
                inlines: vec![InlineNode::Text {
                    v: prompt.to_string(),
                }],
            });
            let solution_ast = compile_blocks(solution);
            let search_text = match ocr_fts_tokens.get(&q.id) {
                Some(extra) if !extra.trim().is_empty() => {
                    format!("{prompt}\n{solution}\n{extra}")
                }
                _ => format!("{prompt}\n{solution}"),
            };

            tx.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, search_title, year, deprecated_2027, answer_source,
                    discrepancy_ids, repeat_of, answer_json, prompt_ast, options_json, hints_ast,
                    solution_ast
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,NULL,NULL,?18)",
                params![
                    q.id,
                    q.topic_id,
                    q.q_type,
                    q.marks,
                    q.neg_marks,
                    q.expected_secs,
                    q.difficulty,
                    i64::from(q.gradeable),
                    q.source_label,
                    q.search_title,
                    q.year,
                    i64::from(q.deprecated_2027),
                    q.answer_source,
                    serde_json::to_string(&q.discrepancy_ids)?,
                    q.repeat_of,
                    answer_json,
                    serde_json::to_string(&prompt_ast)?,
                    serde_json::to_string(&solution_ast)?,
                ],
            )?;
            tx.execute(
                "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
                 VALUES ('QUESTION', ?1, ?2, ?3, ?4)",
                params![q.id, q.topic_id, q.search_title, search_text],
            )?;
            question_inserts += 1;
            fts_inserts += 1;
            gradeable_count += usize::from(q.gradeable);
            deprecated_count += usize::from(q.deprecated_2027);
        }
        if gradeable_count != manifest.counts.gradeable
            || deprecated_count != manifest.counts.deprecated_2027
        {
            bail!("compiled gradeable/deprecated counts disagree with manifest");
        }
        let (card_inserts, card_fts_inserts) = compile_concept_cards(&tx, repo, &valid_topics)?;
        fts_inserts += card_fts_inserts;
        tx.commit()?;
        (
            prereq_inserts,
            asset_inserts,
            question_inserts,
            fts_inserts,
            card_inserts,
            assets_bin_bytes,
            assets_bin_sha256,
        )
    };
    conn.execute_batch("INSERT INTO search_fts(search_fts) VALUES('optimize'); VACUUM; ANALYZE;")?;
    drop(conn);

    std::fs::rename(&tmp_assets, &out_assets).with_context(|| {
        format!(
            "renaming {} -> {}",
            tmp_assets.display(),
            out_assets.display()
        )
    })?;
    tmp_assets_guard.disarm();
    StorageEngine::finalize_content_db_atomic(&tmp_db, out_db)?;
    tmp_db_guard.disarm();
    let db_bytes = std::fs::metadata(out_db)?.len();
    let report = PackReport {
        pack_id: "gate_cs_2027".into(),
        schema_ver: CONTENT_SCHEMA_VERSION,
        content_ver,
        built_at_ms,
        db_bytes,
        db_sha256: sha256_file(out_db)?,
        assets_bin_bytes,
        assets_bin_sha256,
        asset_profile: profile,
        topics: topic_count,
        topic_prereqs: prereq_inserts,
        questions: question_inserts,
        gradeable: manifest.counts.gradeable,
        deprecated_2027: manifest.counts.deprecated_2027,
        assets: asset_inserts,
        fts_rows: fts_inserts,
        concept_cards: card_inserts,
    };
    let manifest_out = out_db.with_file_name("pack_manifest.json");
    let tmp_manifest = manifest_out.with_extension("json.tmp");
    let mut tmp_manifest_guard = RemoveOnDrop::new(tmp_manifest.clone());
    let mut manifest_file = std::fs::File::create(&tmp_manifest)?;
    std::io::Write::write_all(
        &mut manifest_file,
        serde_json::to_string_pretty(&report)?.as_bytes(),
    )?;
    manifest_file.sync_all()?;
    drop(manifest_file);
    std::fs::rename(&tmp_manifest, &manifest_out)?;
    tmp_manifest_guard.disarm();
    Ok(report)
}
