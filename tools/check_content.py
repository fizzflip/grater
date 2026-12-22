#!/usr/bin/env python3
"""Post-compile sanity checks for out/content.db.

T0 skeleton. Implemented alongside T3. Uses stdlib sqlite3.
"""

from __future__ import annotations

import argparse
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def check(db_path: Path) -> int:
    if not db_path.is_file():
        print(
            f"content.db not found: {db_path} (run `python3 tools/grater.py content` first)"
        )
        return 2

    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    checks = {
        "topics": "SELECT COUNT(*) FROM topics",
        "questions": "SELECT COUNT(*) FROM questions",
        "active_questions": "SELECT COUNT(*) FROM questions WHERE deprecated_2027 = 0",
        "assets": "SELECT COUNT(*) FROM assets",
        "fts": "SELECT COUNT(*) FROM search_fts",
    }
    for label, sql in checks.items():
        try:
            print(f"{label}: {conn.execute(sql).fetchone()[0]}")
        except sqlite3.Error as exc:
            print(f"FAIL {label}: {exc}")
            return 1
    conn.close()
    print("TODO(T3): add AST, answer-spec and asset integrity assertions")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--db", type=Path, default=ROOT / "out" / "content.db")
    return check(ap.parse_args().db)


if __name__ == "__main__":
    raise SystemExit(main())
