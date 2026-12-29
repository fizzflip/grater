//! Content pack compiler (`content_repo/` -> `out/content.db` + `pack_manifest.json`).
//!
//! The compiler is a library so integration tests can verify DAG validation,
//! AnswerSpec parity, raw WebP assets, AST compilation, FTS5 and manifest checksums
//! in-process. `gate-pyq/` is read-only: only contents referenced by the manifest
//! are read, never modified.

mod assets;
mod cards;
mod compiler;
mod dag;
mod manifest;
mod markdown_ast;

pub use assets::{AssetMode, PackOptions};
pub use compiler::{
    build_pack, build_pack_with_gate_pyq, build_pack_with_gate_pyq_and_options,
    build_pack_with_options,
};
pub use manifest::PackReport;

#[cfg(test)]
mod tests;
