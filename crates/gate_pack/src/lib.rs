//! Content pack compiler (`content_repo/` -> `out/content.db` + `pack_manifest.json`).
//!
//! The compiler is a library so integration tests can verify DAG validation,
//! AnswerSpec parity, raw WebP assets, AST compilation, FTS5 and manifest checksums
//! in-process. `gate-pyq/` is read-only: only contents referenced by the manifest
//! are read, never modified.

use anyhow::{Context, Result, bail};
use gate_domain::{
    AnswerSpec, AstBlock, InlineNode, SyllabusFile, now_ms, parse_official_answer,
    split_question_md,
};
use gate_storage::{CONTENT_SCHEMA_VERSION, StorageEngine};
use petgraph::algo::toposort;
use petgraph::graph::DiGraph;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssetMode {
    #[default]
    Raw,
    /// Full-resolution contrast-stretched grayscale lossless WebP (`VP8L`).
    GrayLossless,
}

#[derive(Debug, Clone)]
pub struct PackOptions {
    pub asset_mode: AssetMode,
    pub gray_levels: u8,
    pub level_black_pct: u8,
    pub level_white_pct: u8,
    pub keep_color_file: Option<PathBuf>,
    pub asset_cache_dir: Option<PathBuf>,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            asset_mode: AssetMode::Raw,
            gray_levels: 6,
            level_black_pct: 15,
            level_white_pct: 86,
            keep_color_file: None,
            asset_cache_dir: None,
        }
    }
}

impl PackOptions {
    fn transform_profile_id(&self) -> String {
        match self.asset_mode {
            AssetMode::Raw => "raw".into(),
            AssetMode::GrayLossless => format!(
                "gray_l{}_{}_p{}_vp8l",
                self.level_black_pct, self.level_white_pct, self.gray_levels
            ),
        }
    }

    pub fn profile_id(&self) -> String {
        match self.asset_mode {
            AssetMode::Raw => "raw".into(),
            AssetMode::GrayLossless if self.keep_color_file.is_some() => {
                format!("hybrid_{}", self.transform_profile_id())
            }
            AssetMode::GrayLossless => self.transform_profile_id(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackReport {
    pub pack_id: String,
    pub schema_ver: i64,
    pub content_ver: String,
    pub built_at_ms: i64,
    pub db_bytes: u64,
    pub db_sha256: String,
    pub assets_bin_bytes: u64,
    pub assets_bin_sha256: String,
    pub asset_profile: String,
    pub topics: usize,
    pub topic_prereqs: usize,
    pub questions: usize,
    pub gradeable: usize,
    pub deprecated_2027: usize,
    pub assets: usize,
    pub fts_rows: usize,
}

#[derive(Debug, Deserialize)]
struct PackManifest {
    schema_ver: i64,
    source: BTreeMap<String, Option<String>>,
    counts: ManifestCounts,
    assets: BTreeMap<String, AssetMeta>,
    questions: Vec<ManifestQuestion>,
}

struct RemoveOnDrop {
    path: std::path::PathBuf,
    armed: bool,
}

impl RemoveOnDrop {
    fn new(path: std::path::PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if self.armed && self.path.exists() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[derive(Debug, Deserialize)]
struct ManifestCounts {
    questions: usize,
    deprecated_2027: usize,
    gradeable: usize,
    assets_unique: usize,
}

#[derive(Debug, Deserialize)]
struct AssetMeta {
    file: String,
    mime_type: String,
    encoding: String,
    bytes: u64,
}

#[derive(Debug, Deserialize)]
struct ManifestQuestion {
    id: String,
    topic_id: String,
    q_type: String,
    marks: Option<i64>,
    neg_marks: f64,
    expected_secs: i64,
    difficulty: i64,
    gradeable: bool,
    source_label: String,
    year: i64,
    deprecated_2027: bool,
    answer_source: String,
    discrepancy_ids: Vec<String>,
    answer_raw: Option<String>,
    answer: Option<Value>,
    crops: Vec<String>,
    search_title: String,
    md_path: String,
}

fn sha256_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn sha256_file(path: &Path) -> Result<String> {
    let file = std::fs::File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn validate_syllabus_dag(syllabus: &SyllabusFile) -> Result<(usize, f64)> {
    let mut graph = DiGraph::<String, ()>::new();
    let mut idx = HashMap::new();
    let mut active_weight = 0.0;

    for t in &syllabus.topics {
        if idx.contains_key(&t.id) {
            bail!("duplicate syllabus topic id: {}", t.id);
        }
        let node = graph.add_node(t.id.clone());
        idx.insert(t.id.clone(), node);
        if t.weight < 0.0 {
            bail!("topic {} has negative weight {}", t.id, t.weight);
        }
        if t.deprecated_2027 && t.weight != 0.0 {
            bail!(
                "deprecated topic {} must have weight 0.0, got {}",
                t.id,
                t.weight
            );
        }
        if !t.deprecated_2027 {
            active_weight += t.weight;
        }
    }
    for t in &syllabus.topics {
        let to = idx[&t.id];
        for p in &t.prereqs {
            let from = *idx
                .get(p)
                .with_context(|| format!("topic {} has unknown prereq {}", t.id, p))?;
            graph.add_edge(from, to, ());
        }
    }
    if let Err(cycle) = toposort(&graph, None) {
        bail!("syllabus DAG cycle near {}", graph[cycle.node_id()]);
    }
    if (active_weight - 100.0).abs() > 1.0 {
        bail!("active syllabus weights sum to {active_weight:.2}, expected 100.0");
    }
    Ok((syllabus.topics.len(), active_weight))
}

#[derive(Default)]
struct TableState {
    headers: Vec<Vec<InlineNode>>,
    rows: Vec<Vec<Vec<InlineNode>>>,
    current_row: Vec<Vec<InlineNode>>,
}

fn push_inline(target: &mut Vec<InlineNode>, node: InlineNode) {
    if let InlineNode::Text { v } = node {
        if let Some(InlineNode::Text { v: prev }) = target.last_mut() {
            prev.push_str(&v);
        } else {
            target.push(InlineNode::Text { v });
        }
    } else {
        target.push(node);
    }
}

/// pulldown-cmark -> gate_domain AST compiler for upstream text
/// (zero LaTeX, 12 fenced code blocks; handles nested/loose lists without empty items).
fn compile_blocks(md: &str) -> Vec<AstBlock> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);

    let mut blocks = Vec::new();
    let mut inlines: Vec<Vec<InlineNode>> = Vec::new();
    let mut list_stack: Vec<Vec<Vec<InlineNode>>> = Vec::new();
    let mut link_stack: Vec<String> = Vec::new();
    let mut code: Option<(String, String)> = None;
    let mut heading: Option<u8> = None;
    let mut table: Option<TableState> = None;

    for event in Parser::new_ext(md, opts) {
        match event {
            Event::Start(Tag::Paragraph)
            | Event::Start(Tag::Item)
            | Event::Start(Tag::TableCell) => {
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Paragraph) | Event::End(TagEnd::Item) => {
                if let Some(nodes) = inlines.pop()
                    && !nodes.is_empty()
                {
                    if let Some(list) = list_stack.last_mut() {
                        list.push(nodes);
                    } else {
                        blocks.push(AstBlock::Paragraph { inlines: nodes });
                    }
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let (Some(nodes), Some(t)) = (inlines.pop(), &mut table) {
                    t.current_row.push(nodes);
                }
            }
            Event::Start(Tag::List(_)) => {
                list_stack.push(Vec::new());
            }
            Event::End(TagEnd::List(_)) => {
                if let Some(items) = list_stack.pop()
                    && !items.is_empty()
                {
                    if let Some(outer) = list_stack.last_mut() {
                        outer.extend(items);
                    } else {
                        blocks.push(AstBlock::BulletList { items });
                    }
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                if list_stack.len() == 1
                    && let Some(list) = list_stack.last_mut()
                    && !list.is_empty()
                {
                    blocks.push(AstBlock::BulletList {
                        items: std::mem::take(list),
                    });
                }
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, text)) = code.take() {
                    blocks.push(AstBlock::CodeBlock { lang, code: text });
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Heading(_)) => {
                if let (Some(level), Some(nodes)) = (heading.take(), inlines.pop()) {
                    blocks.push(AstBlock::Heading {
                        level,
                        inlines: nodes,
                    });
                }
            }
            Event::Start(Tag::Table(_)) => {
                table = Some(TableState::default());
            }
            Event::End(TagEnd::Table) => {
                if let Some(t) = table.take() {
                    blocks.push(AstBlock::Table {
                        headers: t.headers,
                        rows: t.rows,
                    });
                }
            }
            Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                if let Some(t) = &mut table {
                    t.current_row.clear();
                }
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(t) = &mut table {
                    t.headers = std::mem::take(&mut t.current_row);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(t) = &mut table
                    && !t.current_row.is_empty()
                {
                    t.rows.push(std::mem::take(&mut t.current_row));
                }
            }
            Event::Start(Tag::Strong) | Event::Start(Tag::Emphasis) => {
                inlines.push(Vec::new());
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link_stack.push(dest_url.to_string());
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Link) => {
                if let (Some(dest), Some(children)) = (link_stack.pop(), inlines.pop())
                    && let Some(top) = inlines.last_mut()
                {
                    if dest.starts_with("http://") || dest.starts_with("https://") {
                        for node in children {
                            push_inline(top, node);
                        }
                        push_inline(
                            top,
                            InlineNode::Text {
                                v: format!(" ({dest})"),
                            },
                        );
                    } else {
                        // Preserve relational-algebra pseudo-links like [(A>10) OR (B=18)](r).
                        push_inline(top, InlineNode::Text { v: "[".into() });
                        for node in children {
                            push_inline(top, node);
                        }
                        push_inline(
                            top,
                            InlineNode::Text {
                                v: format!("]({dest})"),
                            },
                        );
                    }
                }
            }
            Event::End(TagEnd::Strong) => {
                if let Some(children) = inlines.pop()
                    && let Some(top) = inlines.last_mut()
                {
                    push_inline(top, InlineNode::Strong { children });
                }
            }
            Event::End(TagEnd::Emphasis) => {
                if let Some(children) = inlines.pop()
                    && let Some(top) = inlines.last_mut()
                {
                    push_inline(top, InlineNode::Emphasis { children });
                }
            }
            Event::Text(t) => {
                if let Some((_, ref mut buf)) = code {
                    buf.push_str(&t);
                } else if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::Text { v: t.to_string() });
                }
            }
            Event::Code(c) => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::InlineCode { v: c.to_string() });
                }
            }
            Event::InlineMath(tex) => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(
                        top,
                        InlineNode::InlineMath {
                            tex: tex.to_string(),
                        },
                    );
                }
            }
            Event::DisplayMath(tex) => {
                blocks.push(AstBlock::DisplayMath {
                    tex: tex.to_string(),
                    fallback_asset_id: None,
                });
            }
            Event::SoftBreak => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::Text { v: " ".into() });
                }
            }
            Event::HardBreak => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::LineBreak);
                }
            }
            _ => {}
        }
    }
    blocks
}

fn verify_source_hashes(
    repo: &Path,
    gate_pyq: &Path,
    source: &BTreeMap<String, Option<String>>,
) -> Result<()> {
    let required_files = [
        ("questions_sha256", gate_pyq.join("data/questions.json")),
        ("syllabus_sha256", gate_pyq.join("data/syllabus.json")),
        ("topics_sha256", gate_pyq.join("data/topics.json")),
        (
            "crop_manifest_sha256",
            gate_pyq.join("site-assets/q/manifest.json"),
        ),
        ("syllabus_yaml_sha256", repo.join("syllabus.yaml")),
        ("topic_aliases_sha256", repo.join("topic_aliases.yaml")),
    ];
    for (key, path) in required_files {
        let want = source
            .get(key)
            .and_then(|v| v.as_deref())
            .with_context(|| format!("manifest.json missing source.{key}"))?;
        let got = sha256_file(&path)
            .with_context(|| format!("reading source file for {key}: {}", path.display()))?;
        if got != want {
            bail!("manifest.json source.{key} stale: {got} != {want}");
        }
    }

    let repeats_path = gate_pyq.join("data/repeats.json");
    let repeats_want = source.get("repeats_sha256").and_then(|v| v.as_deref());
    if repeats_path.is_file() {
        let want = repeats_want.context("manifest.json missing source.repeats_sha256")?;
        let got = sha256_file(&repeats_path)?;
        if got != want {
            bail!("manifest.json source.repeats_sha256 stale: {got} != {want}");
        }
    } else if repeats_want.is_some() {
        bail!("manifest.json specifies source.repeats_sha256 but repeats.json is absent");
    }
    Ok(())
}

/// Compile `content_repo/` into `out_db` + companion `assets.bin` + `pack_manifest.json`.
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

fn is_valid_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn load_keep_color_shas(
    path: Option<&Path>,
    questions: &[ManifestQuestion],
) -> Result<HashSet<String>> {
    let Some(path) = path else {
        return Ok(HashSet::new());
    };
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading keep-color list {}", path.display()))?;
    let by_id: HashMap<&str, &[String]> = questions
        .iter()
        .map(|q| (q.id.as_str(), q.crops.as_slice()))
        .collect();
    let mut keep = HashSet::new();
    for (line_no, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        let crops = by_id.get(trimmed).with_context(|| {
            format!(
                "{}:{}: unknown keep-color question id '{trimmed}'",
                path.display(),
                line_no + 1
            )
        })?;
        for sha in *crops {
            keep.insert(sha.clone());
        }
    }
    Ok(keep)
}

fn maybe_transform_asset(
    sha: &str,
    src_path: &Path,
    src_bytes: Vec<u8>,
    opts: &PackOptions,
    transform_profile: &str,
    keep_color_shas: &HashSet<String>,
) -> Result<Vec<u8>> {
    if opts.asset_mode == AssetMode::Raw || keep_color_shas.contains(sha) {
        return Ok(src_bytes);
    }
    if opts.gray_levels < 2 {
        bail!("gray_levels must be >= 2, got {}", opts.gray_levels);
    }
    if opts.level_black_pct >= opts.level_white_pct || opts.level_white_pct > 100 {
        bail!(
            "invalid level range {}%,{}%",
            opts.level_black_pct,
            opts.level_white_pct
        );
    }
    let cache_path = opts.asset_cache_dir.as_ref().map(|dir| {
        let shard = sha.get(..2).unwrap_or("00");
        dir.join(transform_profile)
            .join(shard)
            .join(format!("{sha}.webp"))
    });
    if let Some(cp) = &cache_path
        && cp.is_file()
        && let Ok(cached) = std::fs::read(cp)
        && is_valid_webp(&cached)
        && cached.len() <= src_bytes.len()
    {
        return Ok(cached);
    }

    let tmp_dir = opts
        .asset_cache_dir
        .as_deref()
        .unwrap_or_else(|| std::path::Path::new("target/test-tmp"));
    std::fs::create_dir_all(tmp_dir)?;
    let tmp_out = tmp_dir.join(format!(".opt_{sha}_{}.webp.tmp", std::process::id()));
    let tmp_guard = RemoveOnDrop::new(tmp_out.clone());
    let level_spec = format!("{}%,{}%", opts.level_black_pct, opts.level_white_pct);
    let levels_spec = opts.gray_levels.to_string();
    let status = Command::new("magick")
        .env("MAGICK_THREAD_LIMIT", "1")
        .env("OMP_NUM_THREADS", "1")
        .arg(src_path)
        .arg("-colorspace")
        .arg("Gray")
        .arg("-level")
        .arg(&level_spec)
        .arg("-posterize")
        .arg(&levels_spec)
        .arg("-define")
        .arg("webp:lossless=true")
        .arg("-define")
        .arg("webp:method=6")
        .arg(&tmp_out)
        .status()
        .context("running `magick` to build grayscale lossless WebP (is ImageMagick installed?)")?;
    if !status.success() {
        bail!("magick failed on {} (exit {status})", src_path.display());
    }
    let opt = std::fs::read(&tmp_out)?;
    if !is_valid_webp(&opt) {
        bail!("magick produced invalid WebP for {}", src_path.display());
    }
    let chosen = if opt.len() < src_bytes.len() {
        opt
    } else {
        src_bytes
    };
    if let Some(cp) = &cache_path {
        if let Some(parent) = cp.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(cp, &chosen)?;
    }
    drop(tmp_guard);
    Ok(chosen)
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
    let content_ver = manifest
        .source
        .get("questions_sha256")
        .and_then(|s| s.as_deref())
        .map(|s| s.get(..12).unwrap_or(s).to_string())
        .unwrap_or_else(|| "unknown".into());
    let conn =
        StorageEngine::create_content_db(&tmp_db, "gate_cs_2027", &content_ver, built_at_ms)?;

    let (
        _topic_inserts,
        prereq_inserts,
        asset_inserts,
        question_inserts,
        fts_inserts,
        assets_bin_bytes,
        assets_bin_sha256,
    ) = {
        let tx = conn.unchecked_transaction()?;

        let mut topic_inserts = 0usize;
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
            topic_inserts += 1;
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
        type PreparedAsset<'a> = (&'a str, &'a str, &'a str, Vec<u8>);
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
                                let path = crop_dir.join(&meta.file);
                                let bytes = std::fs::read(&path).with_context(|| {
                                    format!("reading crop asset {}", path.display())
                                })?;
                                if sha256_bytes(&bytes) != *sha {
                                    bail!("asset {} SHA-256 mismatch (manifest stale)", meta.file);
                                }
                                if !is_valid_webp(&bytes) {
                                    bail!("asset {} is not a valid WebP", meta.file);
                                }
                                if bytes.len() as u64 != meta.bytes {
                                    bail!("asset {} byte length mismatch", meta.file);
                                }
                                let stored = match meta.encoding.as_str() {
                                    "raw" => maybe_transform_asset(
                                        sha,
                                        &path,
                                        bytes,
                                        opts,
                                        transform_profile,
                                        keep_color_shas,
                                    )?,
                                    "zstd" => zstd::encode_all(bytes.as_slice(), 3).with_context(
                                        || format!("zstd compressing asset {}", meta.file),
                                    )?,
                                    other => bail!(
                                        "unsupported asset encoding for {}: {other}",
                                        meta.file
                                    ),
                                };
                                Ok((
                                    sha.as_str(),
                                    meta.mime_type.as_str(),
                                    meta.encoding.as_str(),
                                    stored,
                                ))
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
                        let path = crop_dir.join(&meta.file);
                        let bytes = std::fs::read(&path)
                            .with_context(|| format!("reading crop asset {}", path.display()))?;
                        if sha256_bytes(&bytes) != *sha {
                            bail!("asset {} SHA-256 mismatch (manifest stale)", meta.file);
                        }
                        if !is_valid_webp(&bytes) {
                            bail!("asset {} is not a valid WebP", meta.file);
                        }
                        if bytes.len() as u64 != meta.bytes {
                            bail!("asset {} byte length mismatch", meta.file);
                        }
                        let stored = match meta.encoding.as_str() {
                            "raw" => maybe_transform_asset(
                                sha,
                                &path,
                                bytes,
                                opts,
                                &transform_profile,
                                &keep_color_shas,
                            )?,
                            "zstd" => zstd::encode_all(bytes.as_slice(), 3)
                                .with_context(|| format!("zstd compressing asset {}", meta.file))?,
                            other => bail!("unsupported asset encoding for {}: {other}", meta.file),
                        };
                        Ok((
                            sha.as_str(),
                            meta.mime_type.as_str(),
                            meta.encoding.as_str(),
                            stored,
                        ))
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
                    let q_type = match q.q_type.as_str() {
                        "MCQ" => gate_domain::QuestionType::Mcq,
                        "MSQ" => gate_domain::QuestionType::Msq,
                        "NAT" => gate_domain::QuestionType::Nat,
                        other => bail!("{}: official answer on q_type {other}", q.id),
                    };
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
            if q.neg_marks > 0.0 {
                bail!("{}: positive neg_marks {}", q.id, q.neg_marks);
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
            let search_text = format!("{}\n{prompt}\n{solution}", q.search_title);

            tx.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    discrepancy_ids, answer_json, prompt_ast, options_json, hints_ast,
                    solution_ast
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,NULL,NULL,?16)",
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
                    q.year,
                    i64::from(q.deprecated_2027),
                    q.answer_source,
                    serde_json::to_string(&q.discrepancy_ids)?,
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
        tx.commit()?;
        (
            topic_inserts,
            prereq_inserts,
            asset_inserts,
            question_inserts,
            fts_inserts,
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

    let short_sha = report.db_sha256.get(..12).unwrap_or(&report.db_sha256);
    println!(
        "Built {} ({} bytes, sha256 {}) + assets.bin ({} bytes, {}) | {} topics, {} questions ({} gradeable, {} deprecated), {} assets, {} FTS rows",
        out_db.display(),
        report.db_bytes,
        short_sha,
        report.assets_bin_bytes,
        report.asset_profile,
        report.topics,
        report.questions,
        report.gradeable,
        report.deprecated_2027,
        report.assets,
        report.fts_rows
    );
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_question_md_extracts_prompt_and_solution() {
        let sample = "---\nid: CS-2025-Q1\n---\n\n### Prompt\n\nWhat is $2+2$?\n\n### Solution\n\n$4$ because arithmetic.\n";
        let (p, s) = split_question_md(sample).unwrap();
        assert_eq!(p, "What is $2+2$?");
        assert_eq!(s, "$4$ because arithmetic.");
    }

    #[test]
    fn compile_blocks_handles_paragraph_code_and_list() {
        let blocks = compile_blocks("Intro text.\n\n```c\nint x = 1;\n```\n\n- one\n- two\n");
        assert!(matches!(blocks[0], AstBlock::Paragraph { .. }));
        assert!(
            matches!(&blocks[1], AstBlock::CodeBlock { lang, code } if lang == "c" && code.contains("int x"))
        );
        assert!(matches!(&blocks[2], AstBlock::BulletList { items } if items.len() == 2));
    }

    #[test]
    fn compile_blocks_loose_nested_lists_and_coalesces_text() {
        let md = "1. First item k<n.\n\n2. Second item.\n   - Nested child.\n\n3. Third item.\n";
        let blocks = compile_blocks(md);
        assert_eq!(blocks.len(), 1);
        match &blocks[0] {
            AstBlock::BulletList { items } => {
                assert!(
                    items.iter().all(|it| !it.is_empty()),
                    "unexpected empty bullet_list item: {items:?}"
                );
                assert_eq!(items.len(), 4);
                assert!(matches!(
                    &items[0][..],
                    [InlineNode::Text { v }] if v == "First item k<n."
                ));
                assert!(matches!(
                    &items[2][..],
                    [InlineNode::Text { v }] if v == "Nested child."
                ));
            }
            other => panic!("expected BulletList, got {other:?}"),
        }
    }

    #[test]
    fn compile_blocks_preserves_http_links_and_relational_algebra_notation() {
        let md = "See [RFC 9112](https://httpwg.org/specs/rfc9112.html) and [(A>10) OR (B=18)](r).";
        let blocks = compile_blocks(md);
        assert_eq!(blocks.len(), 1);
        match &blocks[0] {
            AstBlock::Paragraph { inlines } => match &inlines[..] {
                [InlineNode::Text { v }] => assert_eq!(
                    v,
                    "See RFC 9112 (https://httpwg.org/specs/rfc9112.html) and [(A>10) OR (B=18)](r)."
                ),
                other => panic!("unexpected inlines: {other:?}"),
            },
            other => panic!("expected Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn split_question_md_handles_solution_token_order() {
        let bad = "---\nid: x\n---\n\n### Solution\n\nS\n\n### Prompt\n\nP\n";
        assert!(split_question_md(bad).is_err());
    }

    #[test]
    fn pack_options_profile_ids_and_keep_color_loader() {
        assert_eq!(PackOptions::default().profile_id(), "raw");
        let gray = PackOptions {
            asset_mode: AssetMode::GrayLossless,
            ..Default::default()
        };
        assert_eq!(gray.profile_id(), "gray_l15_86_p6_vp8l");
        let hybrid = PackOptions {
            keep_color_file: Some(PathBuf::from("keep.txt")),
            ..gray
        };
        assert_eq!(hybrid.profile_id(), "hybrid_gray_l15_86_p6_vp8l");

        let dir = gate_test_support::TempDirGuard::new("keep_color");
        let good_list = dir.path().join("good.txt");
        std::fs::write(&good_list, "# comment\n\nQ1  # pie chart\n").unwrap();
        let bad_list = dir.path().join("bad.txt");
        std::fs::write(&bad_list, "Q_MISSING\n").unwrap();
        let qs = vec![ManifestQuestion {
            id: "Q1".into(),
            topic_id: "ga.quant".into(),
            q_type: "MCQ".into(),
            marks: Some(1),
            neg_marks: 0.0,
            expected_secs: 90,
            difficulty: 2,
            gradeable: true,
            source_label: "GATE Q1".into(),
            year: 2024,
            deprecated_2027: false,
            answer_source: "OFFICIAL".into(),
            discrepancy_ids: vec![],
            answer_raw: Some("A".into()),
            answer: None,
            crops: vec!["sha_a".into(), "sha_b".into()],
            search_title: "t".into(),
            md_path: "q.md".into(),
        }];
        let resolved = load_keep_color_shas(Some(&good_list), &qs).unwrap();
        assert!(resolved.contains("sha_a") && resolved.contains("sha_b"));
        assert_eq!(resolved.len(), 2);
        assert!(load_keep_color_shas(Some(&bad_list), &qs).is_err());
    }

    #[test]
    fn build_pack_compiles_full_corpus() {
        let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
        let repo = root.join("content_repo");
        if !repo.join("manifest.json").is_file() || !root.join("gate-pyq").is_dir() {
            return;
        }
        let dir = gate_test_support::TempDirGuard::new("pack_unit");
        let out = dir.path().join("content.db");
        let report = build_pack(&repo, &out).unwrap();
        assert_eq!(report.schema_ver, CONTENT_SCHEMA_VERSION);
        assert_eq!(report.topics, 56);
        assert_eq!(report.questions, 3406);
        assert_eq!(report.gradeable, 1505);
        assert_eq!(report.deprecated_2027, 165);
        assert_eq!(report.assets, 3871);
        assert_eq!(report.fts_rows, 3406);
    }
}
