# grater - single entry point for all commands.
# Delegates to tools/grater.py so commands also work without GNU make.
.DEFAULT_GOAL := help

.PHONY: help check content test fmt clippy run-desktop apk verify docs-check

help:
	@python3 tools/grater.py help

check:
	@python3 tools/grater.py check

content:
	@python3 tools/grater.py content

test:
	@python3 tools/grater.py test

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
