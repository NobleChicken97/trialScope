# browsPriv monorepo - common developer tasks.
#
# Every target guards its toolchain with `command -v` and prints SKIP instead of
# failing on a fresh checkout, so `make ci` is green before any code exists.
# See docs/PLAN.md (CP1) and docs/checkpoints.md.

SHELL := /bin/sh
.DEFAULT_GOAL := help

.PHONY: help fmt lint test disk ci reproduce clean local local-server local-web local-smoke local-build

help: ## Show this help
	@awk 'BEGIN {FS = ":.*## "; print "browsPriv targets:"} /^[a-zA-Z0-9_-]+:.*## / {printf "  %-8s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

fmt: ## Format code (skips missing toolchains)
	@if command -v cargo >/dev/null 2>&1 && [ -f Cargo.toml ]; then cargo fmt --all; else echo "SKIP fmt/rust: cargo or Cargo.toml not found"; fi
	@if command -v ruff >/dev/null 2>&1 && [ -d python ]; then ruff format python; else echo "SKIP fmt/python: ruff or python/ not found"; fi
	@if command -v npm >/dev/null 2>&1 && [ -f web/package.json ]; then cd web && npm run format --if-present; else echo "SKIP fmt/web: npm or web/package.json not found"; fi

lint: ## Lint all languages (skips missing toolchains)
	@if command -v cargo >/dev/null 2>&1 && [ -f Cargo.toml ]; then cargo clippy -- -D warnings; else echo "SKIP lint/rust: cargo or Cargo.toml not found"; fi
	@if command -v ruff >/dev/null 2>&1 && [ -d python ]; then ruff check python; else echo "SKIP lint/python: ruff or python/ not found"; fi
	@if command -v npm >/dev/null 2>&1 && [ -f web/package.json ]; then cd web && npm run lint --if-present; else echo "SKIP lint/web: npm or web/package.json not found"; fi

test: ## Run tests (skips missing toolchains)
	@if command -v cargo >/dev/null 2>&1 && [ -f Cargo.toml ]; then cargo test; else echo "SKIP test/rust: cargo or Cargo.toml not found"; fi
	@if command -v pytest >/dev/null 2>&1 && [ -d python ]; then pytest python -q || [ $$? -eq 5 ]; else echo "SKIP test/python: pytest or python/ not found"; fi
	@if command -v npm >/dev/null 2>&1 && [ -f web/package.json ]; then cd web && npm run test --if-present; else echo "SKIP test/web: npm or web/package.json not found"; fi

disk: ## Report disk usage (never fails)
	@if [ -f scripts/disk_check.sh ]; then bash scripts/disk_check.sh || true; else echo "SKIP disk: scripts/disk_check.sh not found"; fi

ci: fmt lint test disk ## Run everything CI runs
	@echo "make ci: all checks passed (or skipped)."

reproduce: ## Rebuild the demo artifacts under data/repro and write SHA256SUMS
	bash scripts/reproduce.sh $(ARGS)

# Local stack (live cloud hosting is paused; see docs/runbooks/local-testing.md).
# Everything binds 127.0.0.1 only: web on 3000, API on 8080, /api/* proxied
# same-origin. Run from WSL2 Ubuntu: the server spawns the Linux release binary.
local: ## Run the local stack: API 127.0.0.1:8080 + web 127.0.0.1:3000 (Ctrl-C stops both)
	@node scripts/local_stack.mjs

local-server: ## Run only the local API server on 127.0.0.1:8080
	@node scripts/local_stack.mjs --server-only

local-web: ## Run only the local web + /api proxy on 127.0.0.1:3000
	@node scripts/local_stack.mjs --web-only

local-smoke: ## Start the local stack, run scripts/public_smoke.py against it, stop (non-zero on failure)
	@node scripts/local_stack.mjs --check

local-build: ## Build the server binary and web/dist for local runs (VITE_API_BASE=)
	@node scripts/local_stack.mjs --build-only

clean: ## Remove build artifacts
	@if command -v cargo >/dev/null 2>&1 && [ -f Cargo.toml ]; then cargo clean; else echo "SKIP clean/rust: nothing to clean"; fi
	@rm -rf python/.pytest_cache python/.ruff_cache web/node_modules web/dist
	@echo "clean done"
