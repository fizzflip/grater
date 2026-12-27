# grater - single entry point for all commands.
# Delegates to tools/grater.py so commands also work without GNU make.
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
	@mkdir -p "$$PWD/target/test-tmp" && TMPDIR="$$PWD/target/test-tmp" cargo test -p gate_storage --test t1_simulations --test t2_quality_gate -- --nocapture && TMPDIR="$$PWD/target/test-tmp" cargo test -p gate_pack --test gate_pack_tests -- --nocapture && TMPDIR="$$PWD/target/test-tmp" cargo test -p gate_scheduler --test t4_simulations -- --nocapture && TMPDIR="$$PWD/target/test-tmp" cargo test -p gate_analytics --test t5_simulations -- --nocapture && TMPDIR="$$PWD/target/test-tmp" cargo test -p gate_ffi --test t6_simulations -- --nocapture

sim-exam:
	@mkdir -p "$$PWD/target/test-tmp" && TMPDIR="$$PWD/target/test-tmp" cargo test --release -p gate_ffi --test exam_prep_sim exam_prep_exhaustive_monte_carlo_sweep -- --ignored --nocapture

audit:
	@cargo audit

deny:
	@cargo deny check

check-content:
	@python3 tools/check_content.py --db out/content.db

cache-stats:
	@du -sh target .sccache 2>/dev/null || true
	@SCCACHE_DIR="$$PWD/.sccache" sccache --show-stats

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
