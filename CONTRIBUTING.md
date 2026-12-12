# Contributing

- Work on a branch; the PR title is a conventional commit, `type(scope): subject`. Scopes are listed in `.github/workflows/pr-title.yml`.
- `make check` runs everything: Rust fmt, clippy and tests (SQLite; set `LOAMZ_TEST_POSTGRES` for PostgreSQL), then the console.
- Changing the API: `make spec` and commit the regenerated `specs/agents/v1/openapi.yaml`; in `web/` run `pnpm gen:api`.
- The reader is Python: `cd services/reader && uv run pytest -q`.
- There is no backward-compatibility burden yet: delete old code instead of shimming.
- Contributions are accepted under the [Apache-2.0 licence](LICENSE), as its section 5 describes.
