{ pkgs, ... }:

{
  # Prebuilt nixpkgs binaries only. grater's Rust crates are NEVER built in nix-store:
  # cargo target and sccache stay inside this project directory (see enterShell).
  languages.rust.enable = true;
  languages.python.enable = true;

  packages = [
    pkgs.git
    pkgs.jq
    pkgs.sqlite
    # Flutter is intentionally excluded from the default shell: nixpkgs' flutter
    # wrapper fetches Android SDK artifacts during shell evaluation, which is slow
    # and not reliably cached. Use `nix-shell -p flutter` or `comma flutter` on demand.
    pkgs.sccache
    pkgs.mold
    pkgs.cargo-nextest
    pkgs.cargo-deny
    pkgs.cargo-audit
    pkgs.taplo
    pkgs.yamllint
    pkgs.markdownlint-cli2
    pkgs.lefthook
    pkgs.ruff
    pkgs.shellcheck
    pkgs.python3Packages.pyyaml
  ];

  enterShell = ''
    export CARGO_TARGET_DIR="$PWD/target"
    export SCCACHE_DIR="$PWD/.sccache"
    export SCCACHE_CACHE_SIZE="10G"
    export SCCACHE_BASEDIRS="$PWD"
    export RUSTC_WRAPPER="sccache"
    mkdir -p "$CARGO_TARGET_DIR" "$SCCACHE_DIR"
    echo "grater devshell ready — target: $CARGO_TARGET_DIR | cache: $SCCACHE_DIR"
  '';

  scripts = {
    check.exec = "python3 tools/grater.py check";
    docs-check.exec = "python3 tools/grater.py docs-check";
    lint.exec = "bash scripts/lint.sh";
    format.exec = "bash scripts/fmt.sh";
    grater.exec = "python3 tools/grater.py \"$@\"";
  };

  tasks = {
    "grater:check".exec = "python3 tools/grater.py check";
    "grater:lint".exec = "python3 tools/grater.py lint";
    "grater:format".exec = "python3 tools/grater.py fmt";
    "grater:content".exec = "python3 tools/grater.py content";
    "grater:test".exec = "python3 tools/grater.py test";
    "grater:verify".exec = "python3 tools/grater.py verify";
  };

  cachix.enable = false;
}
