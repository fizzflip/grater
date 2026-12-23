//! Shared test utilities for grater crates.

use std::path::{Path, PathBuf};

/// Creates a unique temporary directory under `std::env::temp_dir()` and
/// removes it on drop, keeping test artifacts isolated.
pub struct TempDirGuard(PathBuf);

impl TempDirGuard {
    #[must_use]
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("grater_{name}_{}", ulid::Ulid::new()));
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
