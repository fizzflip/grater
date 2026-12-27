"""Shared stdlib-only helpers for grater's Python tooling."""

from __future__ import annotations

import hashlib
import os
import re
import shutil
import tempfile
from pathlib import Path
from typing import BinaryIO

_CHUNK_SIZE = 1 << 20


def sha256_stream(fh: BinaryIO) -> tuple[int, str]:
    """Return (byte_count, sha256_hex) for an open binary stream."""
    h = hashlib.sha256()
    size = 0
    for chunk in iter(lambda: fh.read(_CHUNK_SIZE), b""):
        size += len(chunk)
        h.update(chunk)
    return size, h.hexdigest()


def sha256_file_with_size(path: Path) -> tuple[int, str]:
    """Return (byte_count, sha256_hex) for a file on disk."""
    with path.open("rb") as fh:
        return sha256_stream(fh)


def sha256_file(path: Path) -> str:
    """Return the SHA-256 hex digest of a file on disk."""
    return sha256_file_with_size(path)[1]


def atomic_write_bytes(dst: Path, data: bytes, *, mode: int = 0o644) -> None:
    """Atomically write bytes to dst via temp file, fsync, chmod, and os.replace."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp_path: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="wb",
            dir=dst.parent,
            prefix=f".{dst.name}.",
            suffix=".tmp",
            delete=False,
        ) as tf:
            tmp_path = Path(tf.name)
            tf.write(data)
            tf.flush()
            os.fsync(tf.fileno())
        os.chmod(tmp_path, mode)
        os.replace(tmp_path, dst)
        tmp_path = None
    finally:
        if tmp_path is not None:
            tmp_path.unlink(missing_ok=True)


def atomic_write_text(
    dst: Path, text: str, *, encoding: str = "utf-8", mode: int = 0o644
) -> None:
    """Atomically write UTF-8 text to dst via temp file, fsync, chmod, and os.replace."""
    atomic_write_bytes(dst, text.encode(encoding), mode=mode)


def atomic_copy_file(src: Path, dst: Path, *, mode: int = 0o644) -> None:
    """Atomically copy src to dst via temp file, fsync, chmod, and os.replace."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp_path: Path | None = None
    try:
        with (
            src.open("rb") as sf,
            tempfile.NamedTemporaryFile(
                mode="wb",
                dir=dst.parent,
                prefix=f".{dst.name}.",
                suffix=".tmp",
                delete=False,
            ) as tf,
        ):
            tmp_path = Path(tf.name)
            shutil.copyfileobj(sf, tf, length=_CHUNK_SIZE)
            tf.flush()
            os.fsync(tf.fileno())
        os.chmod(tmp_path, mode)
        os.replace(tmp_path, dst)
        tmp_path = None
    finally:
        if tmp_path is not None:
            tmp_path.unlink(missing_ok=True)


def parse_version_tuple(raw: str) -> tuple[int, ...]:
    """Parse numeric segments from a version string for natural sorting."""
    return tuple(int(part) for part in re.findall(r"\d+", raw))
