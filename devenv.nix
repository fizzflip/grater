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
    pkgs.cargo-nextest
    pkgs.cargo-deny
    pkgs.cargo-audit
    pkgs.taplo
    pkgs.yamllint
    pkgs.markdownlint-cli2
    pkgs.lefthook
    pkgs.prettier
    pkgs.ruff
    pkgs.python3Packages.pyyaml
    pkgs.python3Packages.pydantic
    pkgs.python3Packages.pillow
  ];

  enterShell = ''
    export CARGO_TARGET_DIR="$PWD/target"
    export SCCACHE_DIR="$PWD/.sccache"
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
