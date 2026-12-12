# Loamz Agents

Agents, tools, knowledge, workflows and a console, behind one REST API (`/api/v1`).

- `rs/` the server, in Rust (axum). SQLite for development, PostgreSQL for production.
- `web/` the console (React + Vite), served by the server.
- `reader/` reads documents (Python, runs as its own service).
- `specs/agents/v1/openapi.yaml` the API, generated from the Rust code.
- `deploy/compose/standalone` runs it all with Docker Compose.

Clients (Python, Rust, TypeScript, plain REST) are generated from the spec. The app people use is [loamz-chat](https://github.com/loamz/loamz-chat).

    make check    # fmt, clippy, tests, console
    make spec     # regenerate the OpenAPI file

To run it, see `deploy/compose/standalone/README.md`.
