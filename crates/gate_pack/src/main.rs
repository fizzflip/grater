//! Desktop CLI compiling content_repo/ -> out/content.db + pack_manifest.json.

use anyhow::Result;
use clap::{Parser, Subcommand};
use gate_pack::{build_pack, build_pack_with_gate_pyq};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "gate_pack",
    about = "Compile grater content_repo into content.db"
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
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Build {
            repo,
            out,
            gate_pyq,
        } => {
            if let Some(fixture) = gate_pyq {
                build_pack_with_gate_pyq(&repo, &fixture, &out)?;
            } else {
                build_pack(&repo, &out)?;
            }
        }
    }
    Ok(())
}
