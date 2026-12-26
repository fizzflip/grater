//! Desktop CLI compiling content_repo/ -> out/content.db + assets.bin + pack_manifest.json.

use anyhow::Result;
use clap::{Parser, Subcommand};
use gate_pack::{PackOptions, build_pack_with_gate_pyq_and_options, build_pack_with_options};
use std::path::PathBuf;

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
        #[arg(long, help = "downsample & re-encode WebP crops via magick")]
        optimize_webp: bool,
        #[arg(long, default_value_t = 1080)]
        webp_max_width: u32,
        #[arg(long, default_value_t = 75)]
        webp_quality: u8,
        #[arg(long, help = "cache directory for optimized WebP blobs")]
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
            optimize_webp,
            webp_max_width,
            webp_quality,
            asset_cache_dir,
        } => {
            let opts = PackOptions {
                optimize_webp,
                webp_max_width,
                webp_quality,
                asset_cache_dir,
            };
            if let Some(fixture) = gate_pyq {
                build_pack_with_gate_pyq_and_options(&repo, &fixture, &out, &opts)?;
            } else {
                build_pack_with_options(&repo, &out, &opts)?;
            }
        }
    }
    Ok(())
}
