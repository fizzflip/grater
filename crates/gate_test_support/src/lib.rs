//! Shared test utilities for grater crates.

use std::path::{Path, PathBuf};

/// Creates a unique temporary directory under `std::env::temp_dir()` and
/// removes it on drop, keeping test artifacts isolated.
pub struct TempDirGuard(PathBuf);

impl TempDirGuard {
    #[must_use]
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("grater_{name}_{}", ulid::Ulid::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Deterministic xorshift64 PRNG for repeatable simulations.
pub struct XorShift64(pub u64);

impl XorShift64 {
    #[must_use]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[must_use]
    pub fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.gen_range(i + 1);
            slice.swap(i, j);
        }
    }
}

/// Resolves the workspace root from a crate's `CARGO_MANIFEST_DIR`.
#[must_use]
pub fn repo_root(manifest_dir: &str) -> PathBuf {
    Path::new(manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("crate lives under <root>/crates/<name>")
        .to_path_buf()
}

/// Resolves the compiled content pack: `out/` when built locally, committed
/// `app/assets/` in fresh clones and CI.
#[must_use]
pub fn compiled_content_db(root: &Path) -> Option<PathBuf> {
    [
        root.join("out/content.db"),
        root.join("app/assets/content.db"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

/// Resolves the compiled WebP asset pack: `out/` locally, committed `app/assets/` in CI.
#[must_use]
pub fn compiled_assets_bin(root: &Path) -> Option<PathBuf> {
    [
        root.join("out/assets.bin"),
        root.join("app/assets/assets.bin"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}
