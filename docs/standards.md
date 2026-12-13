# How we write code here

One page. A change that breaks a rule fixes the rule first, in the same pull request, or does not merge.

## Layers

`kernel` (the agent loop and its contracts, no I/O) ← `stores` and `providers` (one outside system each) ← `server` (the product)
← `rs/app` (the program). An arrow means "is used by". Nothing points back.

What can be added to the server is an add-on in `rs/integrations/`. It knows only the contract, `crates/integration`. The server never
names an add-on; only `rs/app` does. The server has to build and run without any.

Inside `server`, a large feature is one folder with the same two files (a small feature, under about 350 lines, stays one file until it grows):

| File | Does | Never |
|---|---|---|
| `<feature>/api.rs` | reads the request, checks standing, calls the service, builds the response | decides anything, touches SQL |
| `<feature>/service.rs` | the use cases, in plain Rust types | knows about HTTP, status codes or JSON bodies |

SQL lives only in `stores`. HTTP calls to other systems live only in `providers`, an add-on or an adapter behind a trait.

## Patterns

- **A seam is a trait** when there are two implementations today: `ConnectionKind` (Loamz Data, MCP), `Model`, `Voice`,
  `DocumentReader`, `CodeRunner`. One implementation and no second in sight: a plain struct.
- **No mode checks.** The server asks a connection what it offers (tools, parts, files, events), never which system it is.
- **Build a thing in one place.** A run (instructions, tools, history) is prepared by one function, for chat and for workflows.
- **Optional features are chosen at start.** A missing code interpreter is a tool that is not offered, not an `if` in a handler.

## Types and errors

- States are enums (`RunState::Succeeded`), never strings compared by hand.
- One error enum per crate (`thiserror`). No `Result<_, String>`. An error becomes an HTTP problem in `error.rs` and nowhere else.
- No `unwrap` or `expect` outside tests (lints enforce it). No `serde_json::Value` where the shape is known.

## Libraries first

Write only what is ours: the product's rules, sign-in, authorization, audit. For the rest use an official or popular library, with
its entry in `rs/DEPENDENCIES.toml` (`cargo xtask check-deps`). One way to do each job: when a second appears, keep the better one and delete the other.

## Size and names

- A file over about 400 lines is two files. A function over about 60 lines is two functions.
- Names say what a thing is for in the product: `standing`, `publish`, `approve`.
- Comments say why. If a comment says what, rename instead.

## Console

- Use the shared design components, generated API types and server-provided permissions. Keep keys out of URLs, browser storage and examples.
- Load workspace data with `useWorkspaceLoad`. Check `isCurrent()` before updating state. Use `requireData` for a required response. Live streams own their reconnect logic.
- A failed request shows the error and **Try again** where the result belongs. Show an empty state only after a successful read. Retry the read without repeating a write.
- Check affected screens at 1280 and 390 px in light and dark. Verify keyboard navigation and keep first-load JavaScript under 170 KB gzip.

## Tests

Through the HTTP API, against real SQLite and real PostgreSQL. No fixed sleeps (`common::eventually`). A bug gets a test that
fails without the fix.

## Before you push

```
cd rs && cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build
```
