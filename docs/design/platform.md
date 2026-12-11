# One platform interface

Status: proposed. Rules it follows: [standards](../standards.md).

## Problem

The server runs alone or with Loamz Data, and it keeps asking which. About 20 places in 9 files check `app.data`, `app.local`,
`app.local_files` or `app.files`. `App` holds 25 things, several of them `Option`s that only make sense together. Chat
(`threads.rs`) and workflows (`engine.rs`) each assemble a run their own way.

## Design

The mode is chosen once, in `main.rs`, as one object:

```rust
/// Where the server runs: on its own, or with Loamz Data. Nothing else asks which.
#[async_trait]
pub trait Platform: Send + Sync {
    /// The person's standing in a workspace; `None` if they do not belong to it.
    async fn standing(&self, who: &Caller, ws: &str) -> Result<Option<Standing>>;
    /// What tools act with when a person asks.
    async fn act_for(&self, who: &Caller) -> Result<Credential>;
    /// What tools act with in a workflow; `None` if the workspace has given it no identity.
    async fn act_for_workflow(&self, ws: &str) -> Result<Option<Credential>>;
    /// The tools this platform adds, by name (Data: `list_tables`, `describe_table`, `query`).
    fn tool_names(&self) -> &'static [&'static str];
    fn tools(&self, scope: &Scope) -> Vec<Arc<dyn Tool>>;
    /// The files knowledge can import.
    fn files(&self) -> Option<Arc<dyn Files>>;
    /// The catalogs an agent may be given.
    async fn catalogs(&self, who: &Caller, ws: &str) -> Result<Vec<Catalog>>;
    /// Workspaces and members kept by this server; `None` when someone else keeps them.
    fn own_workspaces(&self) -> Option<&dyn OwnWorkspaces>;
    /// Events from outside that can start workflows.
    fn events(&self) -> Option<&dyn EventSource>;
}
```

| | `Standalone` | `LoamzData` |
|---|---|---|
| Who is in a workspace | the server's own tables | asked of Data |
| Credential | nothing needed | the person's token, exchanged |
| Extra tools, catalogs, events | none | from Data |
| Files | folders on this disk, uploads | Data's volumes |
| Creating workspaces and members | here | in Data |

`Standalone` lives in `platform/standalone.rs`, `LoamzData` in `platform/data.rs` (today's `data.rs`, `spaces.rs`, `identity.rs`
and the local half of `files.rs` move behind it).

## One way to prepare a run

```rust
/// Everything a run needs, for chat and workflows alike.
pub async fn prepare(app: &App, spec: &AgentSpec, scope: &Scope) -> Result<Prepared>; // instructions + tools
```

`AgentSpec` is what an agent version says (instructions, tools, catalogs, knowledge, skills). `Scope` is where and as whom:
workspace, credential, code session. Chat adds its history; a workflow adds the step's prompt.

## `App` afterwards

```rust
pub struct App {
    pub platform: Arc<dyn Platform>,
    pub stores: Stores,   // every table, one field
    pub models: Models,   // chat, voice, embeddings, document reader
    pub tools: Toolbox,   // code interpreter, web, MCP: what is configured
    pub limits: Limits,
    pub verifier: Verifier,
    pub wake: broadcast::Sender<String>,
}
```

## Steps

Each is one pull request with every test passing. The API does not change.

1. `Platform` with `Standalone` and `LoamzData`; delete every mode check.
2. `prepare` for runs; chat and workflows call it.
3. Feature folders (`api.rs`, `service.rs`). Declare the shared problem responses once: 176 repeated lines today across 85 endpoints.
4. Typed errors and states (24 `Result<_, String>`, states compared as strings).
5. Settings as one `clap` struct, replacing the hand-read environment in `main.rs`.

Done when: no `app.data` or `app.local` outside `platform/`, and the two modes' tests pass unchanged.
