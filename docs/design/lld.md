# Low-level design

The tables, types and rules behind [the high-level design](hld.md).

## 1. Code layout
```
 rs/crates/runtime/src/      knows only tasks
   task.rs        Task, Owned (id + generation), Ended
   store.rs       TaskStore trait (its one implementation is SQL, in stores)
   work.rs        Executor: what runs one kind of task, and why it has to end early
   supervisor.rs  claim, heartbeat, recovery, shutdown
   carry.rs       one task from taken to closed: its time limit, a stop, a crash
   places.rs      the places of each lane, fairness
   bell.rs        "there is work", from here or from another server
   schedule.rs    when a schedule is next due (croner + jiff, as in Loamz Data)
   live.rs        live text for watchers
 rs/crates/kernel/src/       the agent loop
   session.rs     Session, ExecState, Operation, Wake
   next.rs        next(): what to do, from ExecState only
   drive.rs       the loop                        (replaces run.rs)
   context.rs     builds the model context, writes summaries
   tool.rs        Tool, Recovery, Approval; wake_me, ask_agent, write_note
   model.rs, address.rs, voice.rs, web.rs         (kept)
 rs/crates/workflows/src/    the graph: ready, blocked, outcome (kept)
 rs/crates/stores/src/       tasks/, sessions/, workflows.rs, imports.rs: the same in SQL
 rs/crates/server/src/       work/agent.rs, work/step.rs, work/import.rs: one executor each
```

## 2. Tables
New migrations after 0019, in the SQL that SQLite and PostgreSQL share.
```
 tasks  <-- one row per piece of work, whatever kind
   ^
   | agent turn          | workflow step           | import file
 sessions ---< wakes     workflow_runs ---< steps   import_jobs ---< import_files
     |-------< messages        (conversation)
     |-------< operations      (execution state)
     +-------< triggers        events (one body, many wakes)      usage
```
```sql
CREATE TABLE tasks (
  id TEXT PRIMARY KEY, workspace TEXT NOT NULL,
  kind TEXT NOT NULL,                -- agent | step | import
  subject TEXT NOT NULL,             -- the session, run/step or job/file
  line TEXT NOT NULL,                -- one at a time per line: the session id, or the task's own id
  lane TEXT NOT NULL,                -- chat | background | import
  state TEXT NOT NULL,               -- queued | running | done | waiting | failed | stopped
  generation BIGINT NOT NULL,        -- goes up each time a server takes it
  server TEXT NOT NULL, lease_ms BIGINT NOT NULL, due_ms BIGINT NOT NULL,
  stop BIGINT NOT NULL,
  lost BIGINT NOT NULL,              -- servers lost in a row while they held it
  person TEXT NOT NULL,              -- whose sign-in it needs, or '' for a service identity
  bound TEXT NOT NULL,               -- the only server that has that sign-in, or '' for any server
  pinned TEXT NOT NULL,              -- agent or workflow version, model, limits
  reserved BIGINT NOT NULL, input_tokens BIGINT NOT NULL, output_tokens BIGINT NOT NULL,   -- with the agent kernel
  reason TEXT NOT NULL, created_ms BIGINT NOT NULL, started_ms BIGINT NOT NULL, finished_ms BIGINT NOT NULL);
CREATE UNIQUE INDEX tasks_one_running ON tasks (line) WHERE state = 'running';
CREATE UNIQUE INDEX tasks_one_queued  ON tasks (line) WHERE state = 'queued';
CREATE INDEX tasks_queue  ON tasks (lane, workspace, due_ms) WHERE state = 'queued';
CREATE INDEX tasks_leases ON tasks (lease_ms) WHERE state = 'running';
CREATE TABLE servers (id TEXT PRIMARY KEY, seen_ms BIGINT NOT NULL);     -- when each was last alive

CREATE TABLE sessions (
  id TEXT PRIMARY KEY, workspace TEXT NOT NULL, agent TEXT NOT NULL, key TEXT NOT NULL,
  kind TEXT NOT NULL,                -- chat | named | step (private to one workflow step)
  owner TEXT NOT NULL, acts_as TEXT NOT NULL, audience TEXT NOT NULL,   -- see section 7
  state TEXT NOT NULL, reason TEXT NOT NULL,          -- active | paused | ended
  unread BIGINT NOT NULL,            -- 1: the model has not answered the newest input
  request TEXT NOT NULL,             -- the request being answered, or ''
  title TEXT NOT NULL, notes TEXT NOT NULL,
  summary TEXT NOT NULL, summary_to BIGINT NOT NULL,
  token_limit BIGINT NOT NULL, turns_per_hour BIGINT NOT NULL,
  created_ms BIGINT NOT NULL, updated_ms BIGINT NOT NULL,
  UNIQUE (workspace, agent, key));

CREATE TABLE wakes (
  id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  origin TEXT NOT NULL,              -- what makes it the same wake-up, see section 4
  cause TEXT NOT NULL, sender TEXT NOT NULL, reply_to TEXT NOT NULL,
  event_id TEXT NOT NULL, body TEXT NOT NULL,
  due_ms BIGINT NOT NULL, taken_ms BIGINT NOT NULL, UNIQUE (session_id, origin));

CREATE TABLE operations (            -- execution state: every tool call, exactly
  id TEXT PRIMARY KEY,               -- stable for life; given to tools that accept one
  session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  call_id TEXT NOT NULL, seq BIGINT NOT NULL,         -- the model's id, and its place in the conversation
  tool TEXT NOT NULL, tool_hash TEXT NOT NULL, arguments TEXT NOT NULL,
  state TEXT NOT NULL,               -- asked | approval | approved | refused | started | later | done | unsure
  recovery TEXT NOT NULL, identity TEXT NOT NULL,     -- as whom it runs
  outcome TEXT NOT NULL, updated_ms BIGINT NOT NULL);
CREATE INDEX operations_open ON operations (session_id) WHERE state <> 'done' AND state <> 'refused';

CREATE TABLE approvals (             -- every approval, whoever asks
  id TEXT PRIMARY KEY, workspace TEXT NOT NULL,
  subject TEXT NOT NULL,             -- an operation, or a workflow run and step
  question TEXT NOT NULL, state TEXT NOT NULL,        -- waiting | approved | refused
  decided_by TEXT NOT NULL, created_ms BIGINT NOT NULL, decided_ms BIGINT NOT NULL);
```
- `messages` stays as it is, keyed by session. `events`, `triggers` (schedule or topic, with an order key; the target is a session or a workflow) and `usage` (tokens per 5 minutes) are small. `connections` gains a kind and is unique by workspace, kind and address.
- `workflow_runs` and `workflow_steps` stay; their lease columns go, `order_key` and pinned agent versions are added. `import_files` is new.
- Finished tasks are the run history. The partial indexes mean live queries never touch them.

**Today's data:** `threads` become `sessions`, `runs` become `tasks`, `subscriptions` become `triggers`. `mailbox` and `run_events` go.

## 3. Ownership
```
 Server A, generation 1 ---- freezes -------------------- wakes, saves with generation 1 -> refused
                               | lease (15 s) runs out
 Server B ----------------------> takes it, generation 2, continues from the last step --> saved
```
**Every save is one transaction that starts with this guard:**
```sql
UPDATE tasks SET lease_ms = db_now() + 15000, ...
 WHERE id = $1 AND generation = $2 AND state = 'running' AND lease_ms > db_now();
-- no row: ownership is lost. Roll back, stop the local work, save nothing.
```
- An expired lease can be neither used nor renewed, even if nobody else has taken the task yet.
- Time is always the **database's** clock.
- **Heartbeat:** every 5 s, one query per server renews its live tasks and returns stop flags. A task missing from two answers in a row is stopped locally (one may be a task that is just ending). If the database cannot be reached for 15 s, the server stops its own work.
- **Recovery:** every 5 s a server with free places takes over expired tasks, with generation + 1. After 3 servers lost in a row it ends as failed and its session pauses. A task whose executor cannot save counts the same; one that was handed over at shutdown does not.
- **Time limit:** counted by the server that runs the task, from the moment it took it. At the limit the executor has 20 s to reach a saved step, then the task is closed.
- **A person's task** needs their sign-in, which is only ever in memory, so it is bound to the server that has it. When their browser returns to another server, the task is bound to that one and goes on there; after 10 minutes without them it ends as interrupted, with all saved steps kept.

**Stop and finish together:** both update the task row, so one commits first.

| First | Result |
|---|---|
| stop | nothing new is started; the task ends as `stopped`; saved text is kept |
| finish | it is `done`; stop answers "already finished" |

Stop is checked before every model call and every tool call, in the same guarded save. A tool call already under way is dropped here and its outcome handled by its recovery rule.

## 4. Queue, wake-ups, fairness
**Sending** (one transaction): add the wake-up, then make sure the session has a queued task due no later than it.
```sql
INSERT INTO wakes ... ON CONFLICT (session_id, origin) DO NOTHING;      -- a repeat changes nothing
INSERT INTO tasks (... state 'queued', line = session, due_ms) ON CONFLICT (line) WHERE state = 'queued'
  DO UPDATE SET due_ms = the earlier of the two;
```

| Cause | `origin` |
|---|---|
| Message | the id the browser gave it |
| Schedule, timer | `schedule/<trigger>/<due time>`, `timer/<operation>` |
| Event | `event/<event id>` |
| Request, reply, decision | `request/<operation>`, `reply/<operation>`, `decision/<operation>` |

Only the next time of a schedule is stored. Taking it adds the following one in the same transaction, counted from now, so missed times are skipped.

**Claiming** (when signalled, and every 5 s):
```
 1 workspaces that have due work in this lane         one index step per workspace
 2 drop those at their limit; order by who was served longest ago
 3 take the oldest task of each in turn, round and round, until the places are full
 4 WITH picked AS MATERIALIZED (SELECT id ... LIMIT n FOR UPDATE SKIP LOCKED)
   UPDATE tasks SET state = 'running', generation = generation + 1 WHERE id IN picked AND state = 'queued'
   -- picked in a step of its own: PostgreSQL may run a plain subquery once per row, and take more than n
   -- the unique index on line lets one server win
 5 first save of the turn: take the session's due wake-ups into the conversation, set unread = 1
```
So 100,000 events in one workspace cannot hold up another.

| Limit | Now | Cell, per server |
|---|---|---|
| Chat / background / import places | 60 / 40 / 2 | 180 / 150 / 4 |
| Per workspace, in each lane | a quarter, at least 2 | same |
| Per model | calls at once and tokens a minute; slows down on "too many" | same |
| Per tool, Python sandbox | calls at once; 8 sandboxes | set per server |
| Wake-ups taken in one turn | 50, and 64 KB | same |
| Waiting in one inbox | 1,000, then the sender is refused | same |
| Queued in one workspace | 10,000, then publishing is refused; a Data feed simply stops reading | same |

**Ordered events:** a trigger may name a key from the event, such as `invoice_id`. For agents it picks the session. For workflows, a run with the same key waits (`held`) until the one before it ends.

## 5. The agent loop
```rust
pub struct ExecState { pub unread: bool, pub open: Vec<Operation>, pub request: Option<RequestId> }
pub enum Next { Think, Run(Vec<OperationId>), Wait, Unsure(OperationId), Finish }

pub fn next(state: &ExecState) -> Next;     // no I/O, no conversation, no model context
```

| In order, if | Then |
|---|---|
| an operation is `started`, left by a lost server | its recovery rule, see section 6 |
| operations are `asked` or `approved` | `Run`: reads next to each other together, up to 4; anything else alone |
| `unread`, and no open operation or a person has written | `Think` |
| operations wait for an approval or a reply | `Wait` |
| otherwise | `Finish` |

```
 loop
   Think   -> build the model context; reserve tokens; ask; stream live text
              save: reply + new operations + tokens used + unread = 0
   Run     -> needs approval?   save: approval, with the exact arguments
              otherwise         save: started                (skipped for plain reads)
                                call, within its own limit and the time left
                                save: results + messages to send + notes + unread = 1
   Wait    -> finish(waiting)
   Finish  -> finish(done); answer the request in the same transaction
```
`ExecState` is always loaded whole. The conversation is loaded separately, only for `Think`.

**Model context**, rebuilt for each model call: instructions, notes, summary, open operations, then the newest whole turns that fit. A call is never separated from its result. Over 60% of the model's limit, one model call writes a new summary; the conversation itself is not touched. Events are marked as outside data, not instructions. Open operations are written in by us, never by a summary.

**Provider:** the request is written straight to bytes; replies are cut into whole frames before decoding; one retry on 429 or 5xx if no text was shown.

## 6. Operations on the outside world
```rust
pub enum Recovery {
    Retry,            // reading: run again, with today's permissions
    RetrySameId,      // the other side accepts our operation id and drops repeats
    Check,            // ask the other side what happened to this id, then decide
    Ask,              // nobody can know: a person decides. The default for unknown tools
    Interpreter,      // needs live Python variables: tell the agent they are gone
}
pub enum Approval { Never, Always, ByPolicy }

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> &ToolSpec;                         // name, schema, recovery, approval, side by side or alone
    async fn call(&self, op: &OperationId, arguments: Value) -> Result<Answer, ToolError>;
    async fn outcome(&self, op: &OperationId) -> Result<Outcome, ToolError>;   // only for Check
}
pub struct Answer { pub output: Option<ToolOutput>, pub send: Vec<NewWake>, pub notes: Option<String> }
```

| Example | Recovery | Approval |
|---|---|---|
| Query a table | `Retry` | never |
| Update a record, key accepted | `RetrySameId` | by policy |
| Send an email | `Ask` | by policy |
| Transfer money | `Check` | always |
| Python | `Interpreter` | never |
| Unknown MCP tool | `Ask`, alone | by policy |

An approval covers the saved arguments, the tool as it was (`tool_hash`) and the identity. If the tool has changed since, it is asked again.

## 7. Identity and permission

| Question | Rule |
|---|---|
| As whom does it run? | A chat: the person, with their live sign-in, never stored. An always-on agent or a workflow: a service identity an admin gave it, kept in the vault |
| Who may continue a person's interrupted run? | Only that person, signed in again. An admin may stop it, not continue it |
| Permissions changed while waiting? | Checked again when the operation runs, and when a protected result is released. The decider must be allowed to decide at that moment |
| May a powerful agent pass data to someone weaker? | Each service agent has an **audience**: who may ask it and read it. Default: its owner and the admins. Requests from anyone else are refused, and an agent asking for a person counts as that person |
| Which version runs after recovery? | The one pinned when the work was accepted. A session changes to the newest published version only when it has no open operations |
| Files and Python after a move? | Gone. The agent is told, and must fetch again, which checks access again. The existing checks before and after Python (`code/query_files.rs`) and the file cleanup stay |

Every start, end, decision, refusal and change of trigger or audience is in the audit chain.

## 8. Live text
```rust
pub struct Live { parts: RwLock<VecDeque<Part>>, count: watch::Sender<u64> }   // one per running task, at most 1 MB
```
- **One stream per open session:** `GET /sessions/{id}/live`. The browser opens it with the chat and keeps it. Sending a message only answers "accepted"; the text comes on the stream, as do turns started by a schedule or another tab.
- Watchers read from a position and wait on `count`. No stream wakes another; a slow browser holds nobody up. Parts already saved are dropped first; anyone further behind gets the saved messages instead.
- **Ids stay whole numbers,** because the console reads them as numbers: the last saved position in the conversation, then a counter that keeps going up after recovery. So "after id N" always means: the saved messages since then, then what is live.
- **After a server dies** the next event is `message.reset`: drop the text shown since the last saved step; the new text follows. The console and Loamz Chat learn this one event; the others keep their names.
- **How it ended is saved** in the task, so a late browser gets the saved messages and the final event.
- A task on another server: the stream is forwarded from there with the same sign-in.
- Text is sent at most every 40 ms.

## 9. Workflows and imports
- **Workflow step:** finishing one saves its result, works out the ready steps (`ready`, `blocked`, `outcome`) and queues them, in one transaction. They run side by side. An agent step runs the same agent loop in a private session, so it also continues from its last saved step. A prompt may use only steps it depends on. An approval shows its question. Nothing is read while a run waits.
- **Import:** one task per file, side by side within the import places. The job row only counts. A failed file does not stop the others.

## 10. Shutdown and settings
On SIGTERM or Ctrl-C: stop claiming, refuse new messages, let each task reach a saved step (up to 20 s), release the leases so another server continues within 5 s, exit. Time limits: chat 5 min, background 30 min, one tool 1 min, 20 model calls a turn; a wait for a person or a reply does not count.

Budget: spent = `usage` in the window + `reserved` on running tasks. Each model call reserves its own input and output first.

## 11. API
Under `/api/v1/workspaces/{ws}`. No old routes are kept; the console, Loamz Chat (two calls in `chat-bridge`) and the Python client move to these.

| Route | Does |
|---|---|
| `GET, POST /sessions`, `GET, PATCH, DELETE /sessions/{id}` | chats and always-on agents: title, notes, limits, audience, pause |
| `POST /sessions/{id}/messages` | send, with the browser's `id`; answers "accepted" |
| `GET /sessions/{id}/messages` | the saved conversation, in pages |
| `GET /sessions/{id}/live` | the one live stream |
| `POST /sessions/{id}/stop`, `POST /workflow-runs/{id}/stop` | stop the work under way |
| `GET, POST /triggers`, `DELETE /triggers/{id}` | what wakes an agent or starts a workflow |
| `POST /topics/{topic}/messages` | an event from outside, with its own `id` and optional key |
| `GET /approvals`, `POST /approvals/{id}` | decide, for agents and workflows |
| `GET, POST /connections`, `GET, PATCH, DELETE /connections/{id}` | every outside system, with its service identity |
| `POST /collections/{id}/imports` | the one way into knowledge |

## 12. Add-ons
```rust
pub trait Integration: Send + Sync {
    fn id(&self) -> &str;
    fn register(self: Arc<Self>, to: &mut Registry);     // calls only what it offers
}
impl Registry {
    pub fn tools(&mut self, source: Arc<dyn ToolSource>);
    pub fn files(&mut self, files: Arc<dyn Files>);
    pub fn events(&mut self, source: Arc<dyn EventSource>);
    pub fn reader(&mut self, reader: Arc<dyn DocumentReader>);
    pub fn search(&mut self, search: Arc<dyn SearchProvider>);
}
```
A new kind of capability adds one small trait and one method here; existing add-ons and the kernel do not change. MCP is an add-on like the others, so every outside system is one row in Connections and its secret is in the vault. An agent's `catalogs` field becomes `connections: {"loamz-data": {...}}`; tools are named `loamz-data.query`.
