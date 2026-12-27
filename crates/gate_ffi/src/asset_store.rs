//! Cross-platform lock-free positional WebP reader for `assets.bin` or APK.

use anyhow::{Context, Result, bail};
use std::fs::File;
use std::path::Path;

#[cfg(unix)]
fn read_at_once(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.read_at(buf, offset)
}

#[cfg(windows)]
fn read_at_once(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_read(buf, offset)
}

/// Cross-platform lock-free positional exact read, looping over short reads.
fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = read_at_once(file, buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "unexpected end of assets pack",
            ));
        }
        buf = &mut buf[n..];
        offset += n as u64;
    }
    Ok(())
}

pub(crate) struct AssetStore {
    file: File,
    base_offset: u64,
    total_len: u64,
}

impl AssetStore {
    pub(crate) fn open(path: &Path, base_offset: i64, expected_len: i64) -> Result<Self> {
        if base_offset < 0 {
            bail!("negative assets_pack_offset: {base_offset}");
        }
        let file =
            File::open(path).with_context(|| format!("opening assets pack {}", path.display()))?;
        let file_len = file.metadata()?.len();
        let base_u64 = base_offset as u64;
        if base_u64 > file_len {
            bail!("assets_pack_offset {base_u64} exceeds file length {file_len}");
        }
        let total_len = if expected_len < 0 {
            file_len - base_u64
        } else {
            let len_u64 = expected_len as u64;
            let end = base_u64
                .checked_add(len_u64)
                .context("assets pack offset+len overflow")?;
            if end > file_len {
                bail!("assets pack span ({base_u64}..{end}) exceeds file length {file_len}");
            }
            len_u64
        };
        Ok(Self {
            file,
            base_offset: base_u64,
            total_len,
        })
    }

    pub(crate) fn read_exact(&self, byte_offset: i64, byte_len: i64) -> Result<Vec<u8>> {
        if byte_offset < 0 || byte_len <= 0 {
            bail!("invalid asset span: offset={byte_offset}, len={byte_len}");
        }
        let off = byte_offset as u64;
        let len = byte_len as u64;
        let end = off.checked_add(len).context("asset span overflow")?;
        if end > self.total_len {
            bail!(
                "asset span ({off}..{end}) exceeds assets pack length {}",
                self.total_len
            );
        }
        let abs_off = self
            .base_offset
            .checked_add(off)
            .context("asset absolute offset overflow")?;
        let cap = usize::try_from(len).context("asset length exceeds usize")?;
        let mut buf = vec![0u8; cap];
        read_exact_at(&self.file, &mut buf, abs_off)
            .with_context(|| format!("pread asset at {abs_off} ({len} bytes)"))?;
        Ok(buf)
    }
}
