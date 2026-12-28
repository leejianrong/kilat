.DEFAULT_GOAL := help
PW_DEV ?= $(HOME)/.local/pw-dev/usr/lib/x86_64-linux-gnu/pkgconfig
export PKG_CONFIG_PATH := $(PW_DEV):$(PKG_CONFIG_PATH)

help: ## list targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/'

check: ## fast gate: fmt, clippy, tests (what pre-push and CI run)
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

hooks: ## install the pre-push hook
	install -m 755 scripts/pre-push .git/hooks/pre-push

.PHONY: help check hooks
