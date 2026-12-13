# Test chats and deployments

How a developer tries out a version of an agent, and how a tested version is put in front of their own customers. Both are built as written here; the OpenAPI document has every field. All routes are under `/api/v1`, and errors are RFC 9457 problem documents.

## 1. Test chats

A test chat is a person's conversation that tries out one version of an agent instead of following the published one.

| Route | Does |
|---|---|
| `POST /workspaces/{ws}/sessions` `{"agent_id", "version"}` | Starts a test chat. The agent's maker may choose any version, anyone else only the published one. 400 otherwise. |
| `PATCH /workspaces/{ws}/sessions/{id}` `{"version"}` | Changes the version from the next answer on. A call under way finishes on its version. Only for test chats. |
| `GET /workspaces/{ws}/sessions?testing=true&agent_id={agent}` | The person's test chats of that agent. Without `testing`, the list leaves them out. |
| `GET /workspaces/{ws}/sessions/{id}` | `version` says what it tries out. It is absent for every other conversation. |

- Sending, the live stream, stopping and approvals are the same as for any conversation.
- **Published again later:** another person's test of the old published version is refused with 409 when they next write. Its maker's tests keep their version.
- **The playground:** the agent page header reads "Draft v{latest_version} · Published v{published_version}" from `GET /agents/{id}`. Try it starts a test chat with `version = latest_version`, or reuses the newest one from the list. When a new draft is saved, it moves the chat to that version with PATCH.

## 2. Deployments

A deployment puts one version of an agent in front of a developer's own customers, through AG-UI (section 3). It belongs to the workspace.

### The object

```json
{
  "id": "dep_…",
  "agent_id": "…",
  "name": "Customer portal",
  "state": "on",
  "off_reason": null,
  "endpoint": "/api/v1/ag-ui/dep_…",
  "access": {
    "version": 3,
    "tools": ["loamz-data.query", "mcp.shop.orders"],
    "no_ask": ["mcp.shop.orders"],
    "knowledge": ["col_…"],
    "skills": ["refunds"],
    "connections": {"loamz-data": ["c1"]},
    "approved_by": "ana",
    "approved_ms": 1765600000000
  },
  "limits": {"tokens_per_day": 2000000, "messages_per_user_per_hour": 60},
  "keys": [{"id": "key_…", "last4": "9fQa", "created_by": "bob", "created_ms": 0, "last_used_ms": 0}],
  "made_by": "bob",
  "created_ms": 0,
  "updated_ms": 0,
  "allowed": {"change": true, "approve": false, "limits": false, "keys": true, "usage": true, "delete": true}
}
```

- `state` is `on` or `off`.
- `off_reason` is `null`, `switched_off`, `access_withdrawn` or `agent_deleted`.
- `endpoint` is a path on this server's address.
- `access` is `null` until an admin approves it. A deployment cannot be switched on before that.
- A limit set to `null` means no limit of its own; the workspace budget still applies.
- `allowed` says what the caller may do with this deployment, so the screen shows only those actions.

### Routes

All are under `/workspaces/{ws}/deployments`.

| Route | Who | Does |
|---|---|---|
| `GET ?agent_id=` | see below | The deployments the caller may see, newest first |
| `POST` `{"agent_id", "name"}` | agent owner, admin | Makes one: off, no access, no keys. 201 |
| `GET /{id}` | see below | One deployment |
| `PATCH /{id}` `{"name"?, "on"?}` | maker, admin | Renames it, or switches it on or off. Switching on without access: 409 |
| `GET /{id}/access?version=N` | maker, admin | What approving version N would allow (a proposal, below) |
| `PUT /{id}/access` `{version, tools, no_ask, knowledge, skills, connections}` | admin | Approves it. Each list must come from that version, and `no_ask` from `tools`. 400 otherwise |
| `DELETE /{id}/access` | admin | Withdraws it. The deployment switches off (`access_withdrawn`) |
| `PUT /{id}/limits` `{tokens_per_day, messages_per_user_per_hour}` | admin | Sets the limits; `null` takes one away |
| `POST /{id}/keys` | maker, admin | `{"id", "key", "last4", "created_ms"}`. The key is shown in this answer only. At most 2 keys; a third gets 409 |
| `DELETE /{id}/keys/{key}` | maker, admin | Revokes a key. 204 |
| `GET /{id}/usage?days=7` | agent owner, maker, admin | `{"today": {"tokens", "messages", "users"}, "days": [{"day_ms", "tokens"}]}`, days by their start in UTC |
| `DELETE /{id}/users/{user}` | maker, admin | Erases one customer's conversations. `{"conversations": n}`. 409 while one is being answered: ask again |
| `DELETE /{id}` | maker, admin | Deletes the deployment, its keys and its customers' conversations. Tokens used stay counted. 409 while busy |

- Who sees a deployment: the agent's owner, the deployment's maker and admins. Everyone else, viewers included, gets 404.
- Members never see what customers said.
- Every change is in the audit trail.

**The proposal** (`GET /{id}/access?version=N`) lists the version's tools, knowledge, skills and connection parts. Each tool has:
- `offered`: false when this server or workspace cannot give it now, with `why`.
- `asks`: whether it asks the customer before it runs. An admin may put any tool that asks in `no_ask`.

The screen starts from this proposal and lets an admin narrow it.

### Rules

**Upgrade.** An admin switches the version with `PUT /access` and approves its access in the same step.
- New answers use the new version. A turn whose calls are open finishes on its own version.
- A waiting approval is asked again if its tool changed.
- Rolling back is the same call with an older version.
- Publishing an agent never changes a deployment.

**Revocation.**
- **A key is revoked:** it is refused from the next request, and streams opened with it close within 15 s. Answers already accepted finish and are saved.
- **Switched off or access withdrawn:** running and queued answers stop with that reason, and requests get 403. Conversations are kept, and switching on replays nothing.
- **The agent is deleted:** its deployments switch off with `agent_deleted`.
- A deployment keeps running when its maker leaves the workspace.

**Shared data only.** A deployment reads only what its access names, and every customer of the app can see all of it.
- Each call is checked against the access, so a part the model invents is refused.
- Records that belong to one customer come from the developer's own tools (MCP). They receive the customer's id in the `Loamz-User` header, sent by the server and never chosen by the model, and must check it themselves.
- A deployment never gets asking another agent, an always-on agent's own tools (`wake_me`, `write_notes`), viewing files or file uploads. Python and web tools only when the access names them.

**Asking first.** Every tool in a deployment asks the customer before it runs, unless it only reads or an admin put it in `no_ask`.

## 3. The AG-UI endpoint

| Route | Does |
|---|---|
| `POST /ag-ui/{deployment}` | One AG-UI run. Body: `RunAgentInput`. Answer: `text/event-stream` of AG-UI events |
| `POST /ag-ui/{deployment}/stop` `{"threadId"}` | Stops the answer under way |

**Headers** (set by the developer's server; the key never goes to a browser):
- `Authorization: Bearer <key>`
- `Loamz-User: <the customer's id in their app, 1 to 128 bytes>`

**Rules**
- `threadId` names the conversation, separately for each customer. Two customers with the same `threadId` have two conversations.
- Only the newest user message is read. What the agent said before comes from our history, never from the request. Its `id` makes a repeat count once.
- A run without a new message rejoins: `MESSAGES_SNAPSHOT` of what was saved, then what is live.
- A lost connection does not stop the answer.
- **Approval:** the run ends with `RUN_FINISHED` whose `outcome` is `{"type": "interrupt", "interrupts": [{"id", "reason": "tool_approval", "message", "metadata": {"tool", "arguments"}}]}`.
  - The next run answers every interrupt in `resume`: `{"interruptId", "status": "resolved", "payload": {"approve": true or false, "comment"?}}`. `"status": "cancelled"` refuses.
  - A new message on that thread without `resume` gets `RUN_ERROR` with code `interrupt_open`. A run with no new message shows the questions again.
  - Sending the same `resume` again counts once and reads the thread again. A different second answer gets `RUN_ERROR` with code `already_decided`, and an interrupt of another thread or customer `unknown_interrupt`.
- **Stopped:** the run ends with `RUN_FINISHED` whose `outcome` is `{"type": "cancelled"}`.
- **Other ends:** `RUN_ERROR` with code `failed` (the agent could not answer; the reason stays in our log), `forbidden` (the key was revoked or the deployment switched off while the stream was open) or `timeout` (followed for 30 minutes; read it again).
- `tools`, `state` and `context` from the client are accepted and not used yet. Text only.

**Errors before the stream:**

| Status | When |
|---|---|
| 400 | bad body or `Loamz-User` |
| 401 | wrong or revoked key |
| 403 | deployment off |
| 404 | no such deployment |
| 429 | workspace budget, the deployment's tokens a day, or the customer's messages per hour |

Field names follow the official `@ag-ui/core` 1.0.5 types (protocol 1.0), and are tested with `@ag-ui/client`.
