//! Desktop CLI compiling content_repo/ -> out/content.db + assets.bin + pack_manifest.json.

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use gate_pack::{
    AssetMode, PackOptions, build_pack_with_gate_pyq_and_options, build_pack_with_options,
};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliAssetMode {
    Raw,
    GrayLossless,
}

impl From<CliAssetMode> for AssetMode {
    fn from(value: CliAssetMode) -> Self {
        match value {
            CliAssetMode::Raw => AssetMode::Raw,
            CliAssetMode::GrayLossless => AssetMode::GrayLossless,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "gate_pack",
    about = "Compile grater content_repo into content.db + assets.bin"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    Build {
        #[arg(long, default_value = "content_repo")]
        repo: PathBuf,
        #[arg(long, default_value = "out/content.db")]
        out: PathBuf,
        #[arg(long, help = "override read-only gate-pyq fixture path")]
        gate_pyq: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = CliAssetMode::Raw)]
        asset_mode: CliAssetMode,
        #[arg(long, default_value_t = 6)]
        gray_levels: u8,
        #[arg(long, default_value_t = 15)]
        level_black_pct: u8,
        #[arg(long, default_value_t = 86)]
        level_white_pct: u8,
        #[arg(
            long,
            help = "question-ID allowlist kept as exact raw WebP bytes in hybrid mode"
        )]
        keep_color_file: Option<PathBuf>,
        #[arg(long, help = "cache directory for transformed WebP blobs")]
        asset_cache_dir: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Build {
            repo,
            out,
            gate_pyq,
            asset_mode,
            gray_levels,
            level_black_pct,
            level_white_pct,
            keep_color_file,
            asset_cache_dir,
        } => {
            let opts = PackOptions {
                asset_mode: asset_mode.into(),
                gray_levels,
                level_black_pct,
                level_white_pct,
                keep_color_file,
                asset_cache_dir,
            };
            let report = if let Some(fixture) = gate_pyq {
                build_pack_with_gate_pyq_and_options(&repo, &fixture, &out, &opts)?
            } else {
                build_pack_with_options(&repo, &out, &opts)?
            };
            let short_sha = report.db_sha256.get(..12).unwrap_or(&report.db_sha256);
            println!(
                "Built {} ({} bytes, sha256 {}) + assets.bin ({} bytes, {}) | {} topics, {} questions ({} gradeable, {} deprecated), {} assets, {} FTS rows",
                out.display(),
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
        }
    }
    Ok(())
}
