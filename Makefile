# Root entry points. The server is Rust (`rs/`), the console is React + Vite (`web/`), the document reader is Python on its own (`services/reader/`).
.PHONY: help spec lint test web check

help:
	@echo "make spec    regenerate specs/agents/v1/openapi.yaml from the Rust code (a test fails when it is stale)"
	@echo "make lint    cargo fmt --check and clippy"
	@echo "make test    cargo test --workspace (SQLite; set LOAMZ_TEST_POSTGRES for PostgreSQL)"
	@echo "make web     console: generated types, tsc, tests, build"
	@echo "make check   lint + test + web"

spec:
	cd rs && cargo build -q && ./target/debug/loamz-agents openapi > ../specs/agents/v1/openapi.yaml

lint:
	cd rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings

test:
	cd rs && cargo test --workspace

web:
	cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build

check: lint test web
