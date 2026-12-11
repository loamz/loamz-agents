# One platform interface

Status: steps 1 and 2 are done; 3 to 5 are not. Rules it follows: [standards](../standards.md).

## Problem (before step 1)

The server ran alone or with Loamz Data, and kept asking which. About 20 places in 9 files checked `app.data`, `app.local`,
`app.local_files` or `app.files`. `App` held 25 things, several of them `Option`s that only made sense together. Chat
(`threads.rs`) and workflows (`engine.rs`) each assemble a run their own way.

## Design

The mode is chosen once, in `main.rs`, as one object:

The trait is in `rs/crates/server/src/platform/mod.rs`. What it answers:

| Method | Question |
|---|---|
| `standing` | What is this person in this workspace? |
| `act_for`, `act_for_workflow` | What do tools act with? |
| `check_workflow_identity` | Can this token be the workflows' identity? |
| `files`, `volume_missing` | Which files can knowledge import? |
| `tool_list`, `tools` | Which tools does the platform add? |
| `has_catalogs`, `catalogs` | Can an agent be limited to catalogs, and which? |
| `own_workspaces`, `uploads` | Does this server keep workspaces and files itself? |
| `events` | What from outside can start a workflow? |

| | `Standalone` | `LoamzData` |
|---|---|---|
| Who is in a workspace | the server's own tables | asked of Data |
| Credential | nothing needed | the person's token, exchanged |
| Extra tools, catalogs, events | none | from Data |
| Files | folders on this disk, uploads | Data's volumes |
| Creating workspaces and members | here | in Data |

`Standalone` lives in `platform/standalone/`, `LoamzData` in `platform/data/`.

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

1. Done: `Platform` with `Standalone` and `LoamzData`; every mode check deleted.
2. Done: `prepare` for runs; chat and workflows call it.
3. Feature folders (`api.rs`, `service.rs`). Declare the shared problem responses once: 176 repeated lines today across 85 endpoints.
4. Typed errors and states (24 `Result<_, String>`, states compared as strings).
5. Settings as one `clap` struct, replacing the hand-read environment in `main.rs`.

Step 1's test: nothing outside `platform/` asks which mode it is in, and both modes' tests pass with no assertion changed.
