# grater - single entry point for all commands.
# Delegates core commands to tools/grater.py (also runnable without GNU make).
.DEFAULT_GOAL := help

.PHONY: help check content test test-py nextest sim sim-exam lint fmt clippy audit deny check-content cache-stats clean-cache clean-out clean run-desktop apk verify docs-check

help:
	@python3 tools/grater.py help

check:
	@python3 tools/grater.py check

content:
	@python3 tools/grater.py content

test:
	@python3 tools/grater.py test

test-py:
	@python3 -m unittest discover -s tools -p 'test_*.py' -v

nextest:
	@cargo nextest run --workspace

sim:
	@tmp="$${TMPDIR:-$$PWD/target/test-tmp}"; mkdir -p "$$tmp" && TMPDIR="$$tmp" cargo test -p gate_storage --test t1_simulations --test t2_quality_gate -- --nocapture && TMPDIR="$$tmp" cargo test -p gate_pack --test gate_pack_tests -- --nocapture && TMPDIR="$$tmp" cargo test -p gate_scheduler --test t4_simulations -- --nocapture && TMPDIR="$$tmp" cargo test -p gate_analytics --test t5_simulations -- --nocapture && TMPDIR="$$tmp" cargo test -p gate_ffi --test t6_simulations -- --nocapture

sim-exam:
	@tmp="$${TMPDIR:-$$PWD/target/test-tmp}"; mkdir -p "$$tmp" && TMPDIR="$$tmp" cargo test --release -p gate_ffi --test exam_prep_sim exam_prep_exhaustive_monte_carlo_sweep -- --ignored --nocapture

audit:
	@cargo audit

deny:
	@cargo deny check

check-content:
	@python3 tools/check_content.py --db app/assets/content.db --repo content_repo

cache-stats:
	@du -sh target .sccache 2>/dev/null || true
	@if command -v sccache >/dev/null 2>&1; then SCCACHE_DIR="$$PWD/.sccache" sccache --show-stats; else echo "sccache: not installed"; fi

# Disk hygiene: never touches gate-pyq/ (read-only fixture) or content_repo/.
clean-cache:
	@rm -rf .sccache target/test-tmp

clean-out:
	@rm -rf out

clean:
	@rm -rf target .sccache out

lint:
	@python3 tools/grater.py lint

fmt:
	@python3 tools/grater.py fmt

clippy:
	@python3 tools/grater.py clippy

run-desktop:
	@python3 tools/grater.py run-desktop

apk:
	@python3 tools/grater.py apk

verify:
	@python3 tools/grater.py verify

docs-check:
	@python3 tools/grater.py docs-check
