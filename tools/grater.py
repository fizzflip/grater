#!/usr/bin/env python3
"""grater repo CLI.

Stdlib-only so T0 works before any toolchain is installed. The Makefile delegates
all targets here; heavier commands shell out to cargo/flutter when available.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCS = [
    "00-DECISIONS.md",
    "01-MVRL-SPEC.md",
    "02-ARCHITECTURE.md",
    "03-CONTENT-PIPELINE.md",
    "04-DATA-SOURCES.md",
    "05-DEVELOPMENT.md",
    "06-TESTING.md",
    "07-TASK-BOARD.md",
    "08-ROADMAP.md",
]
CRATES = [
    "gate_domain",
    "gate_storage",
    "gate_pack",
    "gate_scheduler",
    "gate_analytics",
    "gate_ffi",
    "gate_test_support",
]
REQUIRED = (
    [
        "Cargo.toml",
        "deny.toml",
        "Makefile",
        "README.md",
        "ATTRIBUTION.md",
        ".gitignore",
        ".editorconfig",
        "tools/grater.py",
        "tools/import_nlplug.py",
        "tools/check_content.py",
        "tools/check_apk.py",
        "tools/build_rust_ffi.sh",
        "tools/requirements.txt",
        ".fvmrc",
        "content_repo/syllabus.yaml",
        "content_repo/topic_aliases.yaml",
        "app/pubspec.yaml",
        "app/analysis_options.yaml",
        "app/flutter_rust_bridge.yaml",
        "app/android/app/build.gradle.kts",
        "app/android/app/src/main/kotlin/com/grater/grater/ContentAssetChannel.kt",
        "app/lib/main.dart",
        "app/lib/render/ast_renderer.dart",
        "devenv.nix",
        "devenv.yaml",
        "devenv.lock",
        "lefthook.yml",
        ".github/workflows/ci.yml",
        "scripts/lint.sh",
        "scripts/fmt.sh",
        "tools/with-toolchain.sh",
        "tools/with-flutter.sh",
    ]
    + [f"docs/{d}" for d in DOCS]
    + [
        path
        for c in CRATES
        for path in (
            [f"crates/{c}/Cargo.toml", f"crates/{c}/src/lib.rs"]
            if c != "gate_pack"
            else [
                f"crates/{c}/Cargo.toml",
                f"crates/{c}/src/lib.rs",
                f"crates/{c}/src/main.rs",
            ]
        )
    ]
)
LOCAL_CORPUS_REQUIRED = ["gate-pyq/data/questions.json"]


def check(*, allow_missing_corpus: bool = False) -> int:
    missing = [p for p in REQUIRED if not (ROOT / p).is_file()]
    corpus_missing = [p for p in LOCAL_CORPUS_REQUIRED if not (ROOT / p).is_file()]
    for p in missing:
        print(f"MISSING  {p}")
    if not allow_missing_corpus:
        for p in corpus_missing:
            print(f"MISSING  {p}")
        missing.extend(corpus_missing)
    elif corpus_missing:
        print(f"WARN: local corpus absent (allowed in CI): {', '.join(corpus_missing)}")
    if missing:
        print(f"FAIL: {len(missing)} required files missing")
        return 1

    text = (ROOT / "content_repo/syllabus.yaml").read_text(encoding="utf-8")
    topic_lines = re.findall(r"^\s*-\s*\{\s*id:[^\n]+", text, re.MULTILINE)
    active = [ln for ln in topic_lines if "deprecated_2027: true" not in ln]
    weights = [float(w) for w in re.findall(r"weight:\s*([0-9.]+)", text)]
    total = sum(w for w in weights if w > 0)
    print(
        f"OK: {len(REQUIRED) + len(LOCAL_CORPUS_REQUIRED) - len(corpus_missing)} required files present"
    )
    print(
        f"OK: syllabus.yaml declares {len(active)} active + {len(topic_lines) - len(active)} deprecated topics, active weight sum = {total:.1f}"
    )
    if len(active) != 54 or abs(total - 100.0) > 1.0:
        print("FAIL: expected 54 active topics and weight sum 100.0")
        return 1

    # Validate syllabus DAG (duplicate IDs, missing prereqs, cycles) using stdlib Kahn's algorithm.
    nodes: dict[str, list[str]] = {}
    dups: list[str] = []
    missing_titles: list[str] = []
    for ln in topic_lines:
        id_m = re.search(r"id:\s*([a-z0-9_.]+)", ln)
        title_m = re.search(r'title:\s*"([^"]+)"', ln)
        pre_m = re.search(r"prereqs:\s*\[([^\]]*)\]", ln)
        if not id_m:
            print(f"FAIL: could not parse topic id from: {ln.strip()}")
            return 1
        tid = id_m.group(1)
        if not title_m:
            missing_titles.append(tid)
        if tid in nodes:
            dups.append(tid)
        prereqs = (
            [p.strip() for p in pre_m.group(1).split(",") if p.strip()] if pre_m else []
        )
        nodes[tid] = prereqs
    if missing_titles:
        print(f"FAIL: syllabus topics missing title: {missing_titles}")
        return 1
    if dups:
        print(f"FAIL: duplicate syllabus topic IDs: {sorted(set(dups))}")
        return 1
    missing_prereqs = [
        (tid, pre) for tid, pres in nodes.items() for pre in pres if pre not in nodes
    ]
    if missing_prereqs:
        print(f"FAIL: syllabus missing prerequisites: {missing_prereqs}")
        return 1
    indeg = {tid: len(pres) for tid, pres in nodes.items()}
    children: dict[str, list[str]] = {tid: [] for tid in nodes}
    for tid, pres in nodes.items():
        for pre in pres:
            children[pre].append(tid)
    queue = [tid for tid, deg in indeg.items() if deg == 0]
    visited = 0
    while queue:
        u = queue.pop()
        visited += 1
        for v in children[u]:
            indeg[v] -= 1
            if indeg[v] == 0:
                queue.append(v)
    if visited != len(nodes):
        cyclic = sorted(tid for tid, deg in indeg.items() if deg > 0)
        print(f"FAIL: syllabus DAG contains cycle involving: {cyclic}")
        return 1
    print(
        f"OK: syllabus DAG is cycle-free ({visited}/{len(nodes)} nodes verified, all titled)"
    )

    # Validate topic_aliases.yaml targets against syllabus node IDs (stdlib only).
    node_ids = set(re.findall(r"^\s*-\s*\{\s*id:\s*([a-z0-9_.]+)", text, re.MULTILINE))
    aliases = (ROOT / "content_repo/topic_aliases.yaml").read_text(encoding="utf-8")
    targets = re.findall(r"^\s{2}\S+:\s*([a-z0-9_.]+)\s*$", aliases, re.MULTILINE)
    bad = sorted(set(targets) - node_ids)
    if bad:
        print(f"FAIL: topic_aliases.yaml has unknown DAG targets: {bad}")
        return 1
    print(f"OK: {len(targets)} topic aliases all resolve to syllabus nodes")

    if not (ROOT / "tools/with-flutter.sh").stat().st_mode & 0o111:
        print("WARN: tools/with-flutter.sh is not executable (chmod +x)")
    return 0


def docs_check() -> int:
    errors = []
    for d in DOCS:
        p = ROOT / "docs" / d
        if not p.is_file() or p.stat().st_size < 100:
            errors.append(f"missing or empty docs/{d}")
    md_files = [
        ROOT / "README.md",
        ROOT / "ATTRIBUTION.md",
        ROOT / "docs/BLOCKERS.md",
        ROOT / "app/lib/bridge/README.md",
    ] + [ROOT / "docs" / d for d in DOCS]
    for md in md_files:
        text = md.read_text(encoding="utf-8")
        for link in re.findall(r"\]\(([^)#]+)(?:#[^)]*)?\)", text):
            if link.startswith(("http://", "https://", "mailto:")):
                continue
            target = (md.parent / link).resolve()
            if not target.exists():
                errors.append(f"broken link in {md.relative_to(ROOT)}: {link}")
    if errors:
        for e in errors:
            print(f"FAIL: {e}")
        return 1
    print(
        f"OK: all {len(DOCS)} docs present, links resolve across {len(md_files)} markdown files"
    )
    return 0


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _copy_file_atomic(src: Path, dst: Path) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = dst.with_name(f".{dst.name}.tmp")
    with src.open("rb") as sf, tmp.open("wb") as df:
        shutil.copyfileobj(sf, df, length=1 << 20)
        df.flush()
        os.fsync(df.fileno())
    os.chmod(tmp, 0o644)
    os.replace(tmp, dst)


def _link_or_copy_atomic(src: Path, dst: Path) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = dst.with_name(f".{dst.name}.tmp")
    if tmp.exists():
        tmp.unlink()
    try:
        os.link(src, tmp)
        os.chmod(tmp, 0o644)
        os.replace(tmp, dst)
        return
    except OSError:
        if tmp.exists():
            tmp.unlink()
    _copy_file_atomic(src, dst)


def _sync_app_assets() -> None:
    """Keep app/assets/{content.db,assets.bin,pack_manifest.json} synced with out/ using SHA-256."""
    out_db = ROOT / "out" / "content.db"
    out_assets = ROOT / "out" / "assets.bin"
    out_manifest = ROOT / "out" / "pack_manifest.json"
    app_assets = ROOT / "app" / "assets"
    if (
        not app_assets.is_dir()
        or not out_db.is_file()
        or not out_assets.is_file()
        or not out_manifest.is_file()
    ):
        return

    dst_db = app_assets / "content.db"
    dst_assets = app_assets / "assets.bin"
    dst_manifest = app_assets / "pack_manifest.json"
    manifest_bytes = out_manifest.read_bytes()
    expected_sha = None
    expected_bytes = None
    expected_assets_sha = None
    expected_assets_bytes = None
    try:
        manifest = json.loads(manifest_bytes.decode("utf-8"))
        expected_sha = manifest.get("db_sha256")
        expected_bytes = manifest.get("db_bytes")
        expected_assets_sha = manifest.get("assets_bin_sha256")
        expected_assets_bytes = manifest.get("assets_bin_bytes")
    except (UnicodeDecodeError, json.JSONDecodeError):
        pass

    already_synced = (
        dst_manifest.is_file()
        and dst_manifest.read_bytes() == manifest_bytes
        and dst_db.is_file()
        and (expected_bytes is None or dst_db.stat().st_size == expected_bytes)
        and isinstance(expected_sha, str)
        and _sha256_file(dst_db) == expected_sha
        and dst_assets.is_file()
        and (
            expected_assets_bytes is None
            or dst_assets.stat().st_size == expected_assets_bytes
        )
        and isinstance(expected_assets_sha, str)
        and _sha256_file(dst_assets) == expected_assets_sha
    )
    if already_synced:
        return

    _link_or_copy_atomic(out_db, dst_db)
    _link_or_copy_atomic(out_assets, dst_assets)
    _copy_file_atomic(out_manifest, dst_manifest)
    print("OK: synced out/{content.db,assets.bin,pack_manifest.json} -> app/assets/")


def run(
    cmd: list[str],
    *,
    cwd: Path | None = None,
    env_overrides: dict[str, str] | None = None,
) -> int:
    exe = shutil.which(cmd[0])
    if exe is None:
        print(f"PREREQ MISSING: {cmd[0]} (see docs/05-DEVELOPMENT.md)")
        return 2
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
    env.setdefault("SCCACHE_DIR", str(ROOT / ".sccache"))
    env.setdefault("SCCACHE_CACHE_SIZE", "10G")
    env.setdefault("SCCACHE_BASEDIRS", str(ROOT))
    if shutil.which("sccache") is not None:
        env.setdefault("RUSTC_WRAPPER", "sccache")
        env.setdefault("CARGO_INCREMENTAL", "0")
    if "PYTHONPATH" not in env:
        site_dirs = sorted((ROOT / ".devenv/profile/lib").glob("python*/site-packages"))
        if site_dirs:
            env["PYTHONPATH"] = os.pathsep.join(str(p) for p in site_dirs)
    if env_overrides:
        env.update(env_overrides)
    print("$", " ".join(cmd))
    return subprocess.call(cmd, cwd=cwd or ROOT, env=env)


def main() -> int:
    ap = argparse.ArgumentParser(prog="grater", description="grater repo CLI")
    ap.add_argument(
        "command",
        choices=[
            "help",
            "check",
            "docs-check",
            "content",
            "test",
            "fmt",
            "lint",
            "clippy",
            "run-desktop",
            "apk",
            "verify",
        ],
    )
    ap.add_argument(
        "--allow-missing-corpus",
        action="store_true",
        help="allow gitignored gate-pyq/ corpus to be absent (for CI)",
    )
    ap.add_argument(
        "--rust-only",
        action="store_true",
        help="skip flutter test when running the `test` command",
    )
    ap.add_argument(
        "--release",
        action="store_true",
        help="build optimized release libgate_ffi.so for `run-desktop`",
    )
    ap.add_argument(
        "--skip-import",
        action="store_true",
        help="skip import_nlplug.py in `content` (CI uses tracked content_repo/)",
    )
    args = ap.parse_args()

    if args.command == "help":
        print("grater — offline GATE 2027 CS revision app\n")
        print("Commands:")
        for name, desc in [
            ("check", "verify repository skeleton and syllabus DAG"),
            ("docs-check", "verify docs and README links"),
            ("content", "import gate-pyq data and compile content.db (T2+T3)"),
            ("test", "cargo test --workspace + Python tests + flutter test"),
            ("fmt", "format all sources (scripts/fmt.sh)"),
            ("lint", "run all linters and format checks (scripts/lint.sh)"),
            ("clippy", "cargo clippy --workspace --all-targets"),
            ("run-desktop", "flutter run -d linux"),
            ("apk", "flutter build apk --release"),
            ("verify", "run check, docs-check, content and test"),
        ]:
            print(f"  {name:<12} {desc}")
        print(
            "\nToolchain: `devenv shell` (prebuilt nixpkgs binaries), or `comma <command>` interactively"
        )
        print(
            "CARGO_TARGET_DIR=./target and sccache keep Rust builds out of nix-store."
        )
        return 0

    if args.command == "check":
        return check(allow_missing_corpus=args.allow_missing_corpus)
    if args.command == "docs-check":
        return docs_check()
    if args.command == "content":
        if not args.skip_import:
            rc = run(
                [
                    sys.executable,
                    "tools/import_nlplug.py",
                    "--gate-pyq",
                    "gate-pyq",
                    "--out",
                    "content_repo",
                ]
            )
            if rc != 0:
                return rc
        rc = run(
            [
                "cargo",
                "run",
                "--release",
                "-p",
                "gate_pack",
                "--",
                "build",
                "--repo",
                "content_repo",
                "--out",
                "out/content.db",
                "--asset-mode",
                "gray-lossless",
                "--gray-levels",
                "6",
                "--level-black-pct",
                "15",
                "--level-white-pct",
                "86",
                "--keep-color-file",
                "content_repo/keep_color_questions.txt",
                "--asset-cache-dir",
                "target/webp-cache",
            ]
        )
        if rc != 0:
            return rc
        rc = run(
            [
                sys.executable,
                "tools/check_content.py",
                "--db",
                "out/content.db",
                "--repo",
                "content_repo",
            ]
        )
        if rc != 0:
            return rc
        _sync_app_assets()
        return 0
    if args.command == "test":
        rc = run(["cargo", "test", "--workspace"])
        if rc != 0 or args.rust_only:
            return rc
        rc = run(
            [
                sys.executable,
                "-m",
                "unittest",
                "discover",
                "-s",
                "tools",
                "-p",
                "test_*.py",
                "-v",
            ]
        )
        if rc != 0:
            return rc
        if (
            not (ROOT / ".fvmrc").is_file()
            or not (ROOT / ".fvm" / "flutter_sdk").exists()
        ):
            print("flutter: skipped (bootstrap with `tools/with-flutter.sh bootstrap`)")
            return 0
        return run(
            ["bash", str(ROOT / "tools/with-flutter.sh"), "flutter", "test"],
            cwd=ROOT / "app",
        )
    if args.command == "fmt":
        return run(["bash", "scripts/fmt.sh"])
    if args.command == "lint":
        return run(["bash", "scripts/lint.sh"])
    if args.command == "clippy":
        return run(["cargo", "clippy", "--workspace", "--all-targets"])
    if args.command == "run-desktop":
        _sync_app_assets()
        if (
            not (ROOT / "app" / "assets" / "content.db").is_file()
            or not (ROOT / "app" / "assets" / "assets.bin").is_file()
            or not (ROOT / "app" / "assets" / "pack_manifest.json").is_file()
        ):
            print(
                "FAIL: missing app/assets/{content.db,assets.bin,pack_manifest.json}; run `python3 tools/grater.py content` first"
            )
            return 1
        ffi_profile = "release" if args.release else "debug"
        release_flag = " --release" if args.release else ""
        return run(
            [
                "bash",
                str(ROOT / "tools/with-flutter.sh"),
                f"bash tools/build_rust_ffi.sh {ffi_profile} linux && cd app && flutter run -d linux{release_flag}",
            ],
            cwd=ROOT,
            # Needed when launching directly via `flutter run` before CMake install bundling.
            env_overrides={
                "FRB_DART_LOAD_EXTERNAL_LIBRARY_NATIVE_LIB_DIR": str(
                    ROOT / "target" / ffi_profile
                )
            },
        )
    if args.command == "apk":
        _sync_app_assets()
        if (
            not (ROOT / "app" / "assets" / "content.db").is_file()
            or not (ROOT / "app" / "assets" / "assets.bin").is_file()
            or not (ROOT / "app" / "assets" / "pack_manifest.json").is_file()
        ):
            print(
                "FAIL: missing app/assets/{content.db,assets.bin,pack_manifest.json}; run `python3 tools/grater.py content` first"
            )
            return 1
        return run(
            [
                "bash",
                str(ROOT / "tools/with-flutter.sh"),
                (
                    "bash tools/build_rust_ffi.sh release android && "
                    "cd app && flutter build apk --release --target-platform android-arm64 && "
                    f"cd .. && {shutil.which('python3') or 'python3'} tools/check_apk.py "
                    "--apk app/build/app/outputs/flutter-apk/app-release.apk "
                    "--expected-db out/content.db "
                    "--expected-assets-bin out/assets.bin"
                ),
            ],
            cwd=ROOT,
        )
    if args.command == "verify":
        rc = check(allow_missing_corpus=args.allow_missing_corpus) or docs_check()
        if rc:
            return rc
        return main_content_and_test(rust_only=args.rust_only)
    return 0


def main_content_and_test(*, rust_only: bool = False) -> int:
    rc = run([sys.executable, "tools/grater.py", "content"])
    if rc != 0:
        return rc
    cmd = [sys.executable, "tools/grater.py", "test"]
    if rust_only:
        cmd.append("--rust-only")
    return run(cmd)


if __name__ == "__main__":
    raise SystemExit(main())
