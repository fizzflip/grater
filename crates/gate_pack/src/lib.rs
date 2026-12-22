//! Content pack compiler library (`content_repo/` -> `out/content.db` + `pack_manifest.json`).
//!
//! Exposing the compiler pipeline as a library target lets T3 integration tests
//! verify DAG validation, answer checks, WebP raw/zstd assets, AST compilation,
//! FTS5 indexing, and manifest checksums in-process.
//!
//! TODO(T3): implement `build_pack(repo, out)`.

/// Temporary T0/T3 placeholder message used by the `gate_pack` CLI binary.
#[must_use]
pub const fn status_message() -> &'static str {
    "gate_pack: not implemented yet (T3)"
}
