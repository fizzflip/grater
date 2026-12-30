//! WebP asset validation, caching, optional grayscale conversion, and prep.

use anyhow::{Context, Result, bail};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::manifest::{AssetMeta, ManifestQuestion, sha256_bytes};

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
    pub(crate) fn transform_profile_id(&self) -> String {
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

pub(crate) struct RemoveOnDrop {
    path: std::path::PathBuf,
    armed: bool,
}

impl RemoveOnDrop {
    pub(crate) fn new(path: std::path::PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub(crate) fn disarm(&mut self) {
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

pub(crate) fn is_valid_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

pub(crate) fn load_keep_color_shas(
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
    if let Some(cp) = &cache_path {
        match std::fs::read(cp) {
            Ok(cached) if is_valid_webp(&cached) && cached.len() <= src_bytes.len() => {
                return Ok(cached);
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(e).with_context(|| format!("reading asset cache {}", cp.display()));
            }
        }
    }

    let tmp_dir = opts
        .asset_cache_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&tmp_dir)?;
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
        let cache_tmp = cp.with_extension(format!("webp.{}.tmp", std::process::id()));
        std::fs::write(&cache_tmp, &chosen)?;
        std::fs::rename(&cache_tmp, cp)?;
    }
    drop(tmp_guard);
    Ok(chosen)
}

pub(crate) type PreparedAsset<'a> = (&'a str, &'a str, &'a str, Vec<u8>);

pub(crate) fn prepare_asset<'a>(
    crop_dir: &Path,
    sha: &'a str,
    meta: &'a AssetMeta,
    opts: &PackOptions,
    transform_profile: &str,
    keep_color_shas: &HashSet<String>,
) -> Result<PreparedAsset<'a>> {
    let path = crop_dir.join(&meta.file);
    let bytes =
        std::fs::read(&path).with_context(|| format!("reading crop asset {}", path.display()))?;
    if sha256_bytes(&bytes) != sha {
        bail!("asset {} SHA-256 mismatch (manifest stale)", meta.file);
    }
    if !is_valid_webp(&bytes) {
        bail!("asset {} is not a valid WebP", meta.file);
    }
    if bytes.len() as u64 != meta.bytes {
        bail!("asset {} byte length mismatch", meta.file);
    }
    let stored = match meta.encoding.as_str() {
        "raw" => {
            maybe_transform_asset(sha, &path, bytes, opts, transform_profile, keep_color_shas)?
        }
        "zstd" => zstd::encode_all(bytes.as_slice(), 3)
            .with_context(|| format!("zstd compressing asset {}", meta.file))?,
        other => bail!("unsupported asset encoding for {}: {other}", meta.file),
    };
    Ok((sha, meta.mime_type.as_str(), meta.encoding.as_str(), stored))
}
