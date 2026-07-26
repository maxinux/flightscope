.DEFAULT_GOAL := help

CARGO ?= cargo
BIN := flightscope

.PHONY: help build release run run-debug test test-lib fmt fmt-check clippy lint ci clean install uninstall

help: ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2}'

build: ## Debug build
	$(CARGO) build

release: ## Release build (opt-level 2 for deps is pre-configured in Cargo.toml)
	$(CARGO) build --release

run: ## Run the debug build (RUST_LOG=info)
	RUST_LOG=info $(CARGO) run

run-debug: ## Run the debug build with verbose adapter-level logging
	RUST_LOG=debug $(CARGO) run

test: ## Run the full test suite
	$(CARGO) test

test-lib: ## Run only the library's unit tests (skip integration/doc tests)
	$(CARGO) test --lib

fmt: ## Apply rustfmt
	$(CARGO) fmt

fmt-check: ## Check formatting without modifying files
	$(CARGO) fmt --check

clippy: ## Lint with clippy across all targets
	$(CARGO) clippy --all-targets

lint: fmt-check clippy ## fmt-check + clippy

ci: lint test ## Full local CI gate: lint + test

clean: ## Remove build artifacts
	$(CARGO) clean

install: release ## Install the release binary to ~/.local/bin
	install -Dm755 target/release/$(BIN) $(HOME)/.local/bin/$(BIN)

uninstall: ## Remove the installed binary from ~/.local/bin
	rm -f $(HOME)/.local/bin/$(BIN)
