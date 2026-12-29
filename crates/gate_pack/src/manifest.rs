//! Content manifest schemas, report output, and source hash verification.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufReader, Read};
use std::path::Path;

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
    #[serde(default)]
    pub concept_cards: usize,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PackManifest {
    pub(crate) schema_ver: i64,
    pub(crate) source: BTreeMap<String, Option<String>>,
    pub(crate) counts: ManifestCounts,
    pub(crate) assets: BTreeMap<String, AssetMeta>,
    pub(crate) questions: Vec<ManifestQuestion>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ManifestCounts {
    pub(crate) questions: usize,
    pub(crate) deprecated_2027: usize,
    pub(crate) gradeable: usize,
    pub(crate) assets_unique: usize,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AssetMeta {
    pub(crate) file: String,
    pub(crate) mime_type: String,
    pub(crate) encoding: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ManifestQuestion {
    pub(crate) id: String,
    pub(crate) topic_id: String,
    pub(crate) q_type: String,
    pub(crate) marks: Option<i64>,
    pub(crate) neg_marks: f64,
    pub(crate) expected_secs: i64,
    pub(crate) difficulty: i64,
    pub(crate) gradeable: bool,
    pub(crate) source_label: String,
    pub(crate) year: i64,
    pub(crate) deprecated_2027: bool,
    pub(crate) answer_source: String,
    pub(crate) discrepancy_ids: Vec<String>,
    #[serde(default)]
    pub(crate) repeat_of: Option<String>,
    pub(crate) answer_raw: Option<String>,
    pub(crate) answer: Option<Value>,
    pub(crate) crops: Vec<String>,
    pub(crate) search_title: String,
    pub(crate) md_path: String,
}

pub(crate) fn sha256_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn sha256_file(path: &Path) -> Result<String> {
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

pub(crate) fn verify_source_hashes(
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
