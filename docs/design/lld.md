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
   agent.rs           per-turn configuration and host services
   execution/mod.rs   AgentLoop::run prepares a turn, Turn::execute runs one action per checkpoint
   execution/         control, checkpoint, model generation, streaming and tool coordination
   decision.rs        next() selects an action from ExecState alone
   session/           transcript, pending operations, Step and the SessionStore contract
   context/           messages, token estimates, memory updates and prompts
   tool/              contracts, registry, dispatch and built-in tools
   event.rs           live events for watchers
   model.rs, topic.rs, voice.rs, web.rs
 rs/crates/workflows/src/    the graph: ready, blocked, outcome, upstream_steps (kept)
 rs/crates/stores/src/       tasks/, sessions/, workflows/ (runs, steps), approvals.rs, events.rs, imports.rs
 rs/crates/server/src/       work.rs starts one executor per kind: sessions/agent.rs (chats and workflow steps),
                             knowledge/import.rs (files). connections/: a workspace's connections and their secrets
 rs/crates/integration/src/  the contract: all that the server and an add-on know of each other
 rs/integrations/            loamz-data, mcp, exa, document-reader: one crate each, behind the contract
 rs/app/                     the program: the server with the add-ons it is built with
```

## 2. Tables
The migrations are the definition, with a reason for every column that needs one: `0020_tasks.sql`, `0021_sessions.sql`, `0022_chats.sql`, `0023_model_cache.sql`, `0024_one_runtime.sql`, `0025_always_on.sql`, `0026_connections.sql`. They use the SQL that SQLite and PostgreSQL share. A migration that is merged is never edited.
```
 tasks  <-- one row per piece of work, whatever kind
   ^
   | agent turn          | workflow step           | import file
 sessions ---< wakes     workflow_runs ---< steps   import_jobs (counts only)
     ^                                          |
     +------------ an agent step's own session -+
     |-------< messages        (conversation)
     |-------< operations      (execution state)
     +-------< triggers        events (one body, many wakes)      usage
```

| Table | Holds | Worth knowing |
|---|---|---|
| `tasks` | one row per piece of work | `line`: one running and one queued at most, by two unique indexes. `bound`: the only server that has the person's sign-in. `lost`: servers lost in a row |
| `servers` | when each server was last alive | |
| `sessions` | who the agent is here, its notes and summary | `kind`: chat, always_on or step. `unread`: nothing, answers of tools, or news from outside. An always-on agent also has `audience`, `paused` and the version an admin approved for its tools |
| `session_messages` | the conversation | `cause` says whether a person, a schedule, a timer or an event put it there |
| `wakes` | why it wakes up | unique by `origin`: the same reason counts once. A request of another agent names its `sender`, how many requests deep it is (`hops`), and when its answer went back |
| `operations` | every tool call, exactly | `standing`: asked, approval, approved, refused, started, unsure, done |
| `approvals` | every question to a person | about a call (`operation_id`), a workflow's approval step (`run_id`, `step_id`), or both when the agent of a step asks |
| `triggers` | what wakes a session or starts a workflow: a schedule or a topic | names a session or a workflow, never both |
| `events` | what happened | kept once per workspace, topic and the sender's `id` (`origin`) |
| `workflow_runs`, `workflow_steps` | a run with its own copy of the definition, and how far each step is | `session_id`: the private session of an agent step |
| `import_jobs` | what an import has counted | each file is a task, with the file in `pinned` |
| `token_usage` | tokens per 5 minutes | |
| `connections` | a workspace's connections to outside systems | one per workspace, kind and address. `secret_ref` points into the vault; the secret itself is never here |
| `event_cursors` | how far a connection's events were read | a connection that is added again starts anew |

- Finished tasks are the run history. The partial indexes mean live queries never touch them.

**Today's data:** `threads` become `sessions`, `runs` become `tasks`, `subscriptions` become `triggers`. `mailbox` and `run_events` go. Workflow runs and imports that were under way when the server is updated end (`stopped`, `failed`) and can be started again; what workflow steps used moves into `token_usage`.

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
**The same transaction goes on to the end of the step:** it writes what was done, takes in what came from outside, decides what is next, and if that is nothing it closes the turn and queues the next one. So a message can never fall between "nothing left to do" and "finished".

- Locks are always taken in this order: the running task, the session, the workspace (only for the audit chain and a budget), the queued task.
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
 5 every save of the turn, when no call is open: take the session's due wake-ups into the conversation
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

**Ordered events (not built yet):** a trigger may name a key from the event, such as `invoice_id`. For agents it picks the session. For workflows, a run with the same key waits (`held`) until the one before it ends. Until then an always-on agent takes its events one turn at a time, which keeps them in order, and workflow runs do not wait for each other.

## 5. The agent loop
```rust
pub struct ExecState { pub unread: Unread, pub open: Vec<Operation> }        // Unread: Nothing, Answers, News
pub enum Next { Do(Todo), End(End) }
pub enum Todo { Think(..), Call(Vec<Operation>), Check(Operation), Doubt(Operation), Tell(Operation, Told) }

pub fn next(state: &ExecState) -> Next;     // no I/O, no conversation, no model context
```

| In order, if | Then |
|---|---|
| a call is `started`, left by a lost server or without an answer in time | its recovery rule, see section 6 |
| calls are `asked` or `approved` | `Call`: reads next to each other together, up to 4; anything else alone |
| a call is `refused` | `Tell` the model |
| news from outside, or answers and no call is open | `Think` |
| calls wait for a person | end as waiting |
| otherwise | end as done |

```
 loop
   Think   -> build the model context; ask; stream live text
              save: reply + new calls (those that need it, with their question to a person) + tokens used
   Call    -> save: started                (skipped for plain reads)
              call, within its own limit and the time left
              save: answers + wake-ups it set + its notes
```
The store loads the complete `ExecState` when it chooses an action. The executor loads the conversation once when a turn starts and updates its local copy at each checkpoint.

To follow one turn, start in [Turn::execute](../../rs/crates/kernel/src/execution/mod.rs). It runs the action the store selected, then [saves a checkpoint](../../rs/crates/kernel/src/execution/checkpoint.rs). The store calls [next](../../rs/crates/kernel/src/decision.rs) inside the save transaction. It returns the new action or the final state. A replacement worker can resume from that decision even after the model has summarized earlier messages.

**Model context**, rebuilt for each model call: the instructions, what the agent remembers (notes and summary) as a message of its own, then the newest whole turns that fit. What changes least comes first and nothing shown once is changed, so the provider need not read the same beginning twice. How long it is comes from the provider's own count of the last request; only what came later is guessed. A call is never separated from its result. Over 60% of the model's limit, one model call notes what is worth remembering of the older part; the conversation itself is not touched. The request shows only that part, not what is noted already, and the task stands behind the text: a model that sees the old notes writes them again and passes over what is new, and one that reads a person's question last answers it. A short message of a person whose numbers, dates or ids are in no note is kept word for word. **The memory is only added to**, so a later line counts over an earlier one. When it is longer than a fifth of the limit (4,000 tokens at most), a request of its own first asks for the same memory in fewer words: a text that is rewritten every time loses a little each time, and what is lost once is gone. An answer that lost more than half of the numbers, dates and ids is not taken; the memory then stays as it was, and only at twice that length its oldest lines go. Events are marked as outside data, not instructions. Open calls are written in by us, never by a summary. An answer that comes after other talk is told as news where it came, because a provider wants every call answered right behind it.

**Provider:** the request is written straight to bytes; replies are cut into whole frames before decoding; one retry on 429, 5xx or no connection, before any text is shown; after a 429 everybody waits as long as the provider says. Nothing is stored there (`store: false`). Each conversation has its own cache key (the session id), and the tokens read from the cache are recorded with every turn. An answer with sealed reasoning is kept as it came (`messages.original`) and goes back to the same model unchanged until the memory takes it over; another model gets the plain words, and so does one that refuses the original. A token budget counts cached tokens in full.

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
    fn spec(&self) -> ToolSpec;                          // name, description, schema
    fn rules(&self) -> Rules;                            // recovery and approval; default: Ask, ByPolicy
    async fn call(&self, operation: &str, arguments: Value) -> Result<Answer, ToolError>;
    async fn outcome(&self, operation: &str) -> Result<Outcome, ToolError>;    // only for Check
}
pub struct Answer { pub output: ToolOutput, pub wake: Option<Later>, pub notes: Option<String> }
pub enum ToolError { Failed(String), NoAnswer }
```
`Failed` means it did not happen, with the reason for the model. `NoAnswer` means nobody can say: the call was sent and the connection broke or the time ran out. Then the tool's recovery rule decides, as after a lost server; it is never told to the model as a failure.

| Example | Recovery | Approval |
|---|---|---|
| Query a table | `Retry` | never |
| Update a record, key accepted | `RetrySameId` | by policy |
| Send an email | `Ask` | by policy |
| Transfer money | `Check` | always |
| Python | `Interpreter` | never |
| Unknown MCP tool | `Ask`, alone | by policy |

An approval covers the saved arguments and `tool_hash`: the tool as it was, and as whom it runs. If either has changed since, it is asked again. "It may have happened, run it again?" is the same kind of question, in the same list.

## 7. Identity and permission

| Question | Rule |
|---|---|
| As whom does it run? | A chat: the person, with their live sign-in, never stored. An always-on agent or a workflow: nobody, so each connection is used with its own secret (kept in the vault), and only in a version an admin approved; otherwise without tools |
| Who may continue a person's interrupted run? | Only that person, signed in again. An admin may stop it, not continue it |
| Permissions changed while waiting? | Checked again when the operation runs, and when a protected result is released. The decider must be allowed to decide at that moment |
| May a powerful agent pass data to someone weaker? | Each always-on agent has an **audience**: its owner and the admins (the default), or every member. Only they may write to it and read it. An agent asking it counts as the owner of the asking session: allowed when that is the agent's owner, or when the audience is every member |
| Which version runs after recovery? | The one pinned when the work was accepted. A session changes to the newest published version only when it has no open operations |
| Files and Python after a move? | Gone. The agent is told, and must fetch again, which checks access again. The existing checks before and after Python (`code/query_files.rs`) and the file cleanup stay |

Every end of a turn, decision, refusal and change of trigger or audience is in the audit chain. The start is in `tasks`.

## 8. Live text
```rust
pub struct Live { buffer: Mutex<Buffer>, count: watch::Sender<u64> }   // one per session that works or is watched, at most 1 MB
```
- **One stream per open session:** `GET /sessions/{id}/live`. The browser opens it with the chat and keeps it. Sending a message only answers "accepted"; the text comes on the stream, as do turns started by a schedule or another tab.
- Watchers read from a position and wait on `count`. No stream wakes another; a slow browser holds nobody up. The oldest parts are dropped first; whoever is further behind is told so, and gets the saved messages instead.
- **Ids stay whole numbers,** because the console reads them as numbers: the last saved position in the conversation, then how often the task was taken, then a counter; so they keep going up after recovery. So "after id N" always means: the saved messages since then, then what is live.
- **What the agent read:** `message.taken` says which message the turn took in. Its id lies before the saved place it was written at, so whoever reads the conversation afterwards does not get it a second time.
- **How a client follows:** read the session (it says `live`), open the stream after that id, fold the events over what was read. When a turn ends, after `message.reset` or `session.changed`, or when the stream breaks: read again and open behind it. Beginning and coming back are the same.
- **After a server dies** the next event is `message.reset`: drop the text shown since the last saved step; the new text follows. The console and Loamz Chat learn this one event; the others keep their names.
- **How it ended is saved** in the task, so a late browser gets the saved messages and the final event.
- **A chat has one server at a time,** the one that has the person's sign-in. The others pass on what concerns it (`LOAMZ_AGENTS_ADDRESS` is where they reach each other), with the same sign-in and once only. If that server cannot be reached, the one that was asked takes the chat over. Not covered: two servers that both reach the database but not each other; the console looks again after 30 s without a sign of life.
- Text is sent at most every 40 ms.

## 9. Workflows, events and imports
Nothing looks at runs on a timer. A run moves on in the transaction that ends one of its steps, so a server that is lost leaves nothing half done.
```
 start ----> steps that need nothing: an agent step gets a session of its own and a turn; an approval step a question
 a step ends (its session's turn is over, or a person decides)
     same transaction: save its answer -> skip what can never run -> start what is ready -> end the run when nothing is left
```
- **An agent step** is a session of kind `step`: nobody's chat, background lane. It runs the agent loop as every agent does, so it continues from its last saved step, asks before it acts, and counts its tokens in `token_usage`. Its prompt may use only the answers of the steps before it (`upstream_steps`); a prompt that cannot be filled in fails the step.
- **An approval step** puts a question in `approvals`. Whoever started the run or made the workflow decides it with `POST /approvals/{id}`; the comment is the step's answer. A refusal fails the step and skips what comes after it. When the agent of a step asks before it acts, the question names the run and the step, and the step waits until it is decided.
- **Stop:** the run becomes `stopped`, its open steps `skipped` and its questions `stopped`, in one transaction. Then, in a second one, the tasks of its agents are asked to stop: a save holds its task before the workspace, so doing both at once could make the two wait for each other. A turn that still saves after that changes nothing in the run.
- **Events:** publishing keeps the event once (`origin` is the sender's own `id`) and, in the same transaction, wakes every session and starts a run of every published workflow that listens: all hear it or nobody does. Sending the same `id` again answers `delivered: 0`. With 10,000 turns queued in the workspace it is refused (503), so it can be sent again later. The run is the publisher's, or the workflow owner's when a system published.
- **Import:** one task per file, side by side within the import places, bound to the server that has the owner's sign-in. The task's end and the file's count are one transaction; the job is over with its last file. A file that cannot be read is left out with its reason; the others go on. A sign-in that ended stops the whole import: the files not begun are stopped, what was indexed stays. When the owner looks from another server and theirs is gone, the files move there. The report names the files in the order of their paths.

## 9b. Always-on agents
An always-on agent is a session of kind `always_on` that one person made from an agent, with a name. Nobody's sign-in is used. It wakes when someone in its audience writes to it, on its triggers (a schedule or a topic), when it set a timer (`wake_me`), and when another agent asks it something.
- **Tools.** Its own tools are always there: `wake_me` and `write_notes`, plus `ask_agent` when there is anyone it may ask. The agent's other tools come only in the version an admin approved (`PUT /sessions/{id}/tool-access`), reading with the secrets of the workspace's connections, as a workflow step does. Who may reach it decides who sees what those tools read, so when anyone but an admin changes its audience, the approval is taken back.
- **Switched off** (`paused`), nothing wakes it. Its queued turn is moved to a time that never comes (2100), and the turn under way is stopped. Switched on again, it takes in what waited.
- **Asking another agent.** `ask_agent` sends the question with the answer of the call: a wake-up of the asked agent with `origin = request/<operation>` and the asking session as `sender`. The asker finishes its turn. When the asked agent's turn ends, every request it took in gets the last thing it said (or why it could not answer) as a wake-up of the asker with `origin = reply/<wake>`. A turn that waits for a person answers when it ends. Both are written under the workspace lock, so two agents that ask each other at the same moment lock in the same order: each its own task first, then the workspace. A question may go at most three agents deep (`MAX_REQUEST_DEPTH`).
- **Erasing its owner** leaves it to the admins: its owner becomes `erased`.
- **Several servers:** an always-on agent is worked on by any server, so its live text shows only to watchers on the server working it. What it saved shows everywhere.

## 10. Shutdown and settings
On SIGTERM or Ctrl-C: stop claiming, let each task end or reach a saved step (up to 20 s), and keep answering and streaming until then; release the leases so another server continues within 5 s; end the streams; exit. Give a container 30 s to stop. Time limits: chat 5 min, background 30 min, one tool 1 min, 20 model calls a turn; a wait for a person or a reply does not count.

| Setting | Default | Means |
|---|---|---|
| `LOAMZ_AGENTS_CHAT_PLACES` | 60 | chats worked on at once |
| `LOAMZ_AGENTS_BACKGROUND_PLACES` | 40 | turns without a person |
| `LOAMZ_AGENTS_MODEL_CONTEXT` | 128000 | tokens the model can be shown |
| `LOAMZ_AGENTS_ADDRESS` | none | where the other servers reach this one; needed with more than one |

Budget: spent = `token_usage` in the window (all tokens, cached ones too) + `reserved` on running tasks. Each model call reserves its own input and output first.

## 11. API
Under `/api/v1/workspaces/{ws}`. No old routes are kept; the console, Loamz Chat (`chat-bridge`) and the Python and Rust clients use these. In a chat or an always-on agent, the agent asks in the conversation (`asks` of the session), and the same `POST /approvals/{id}` answers; a run lists its questions as `approvals`.

| Route | Does |
|---|---|
| `GET, POST /sessions`, `GET, PATCH, DELETE /sessions/{id}` | chats and always-on agents (`kind`): title, audience, switched on or off |
| `PUT, DELETE /sessions/{id}/tool-access` | an admin lets one version of an always-on agent use its tools |
| `POST /sessions/{id}/messages` | send, with the browser's `id`; answers "accepted" |
| `GET /sessions/{id}/messages` | the saved conversation, in pages |
| `GET /sessions/{id}/live` | the one live stream |
| `POST /sessions/{id}/stop`, `POST /workflow-runs/{id}/stop` | stop the work under way |
| `GET, POST /triggers`, `DELETE /triggers/{id}` | what wakes an always-on agent (schedule or topic) or starts a workflow (topic) |
| `POST /topics/{topic}/messages` | an event from outside, with its own `id` |
| `GET /approvals`, `POST /approvals/{id}` | decide, for agents and workflows |
| `PUT, DELETE /workflows/{id}/versions/{version}/tool-access` | an admin lets the agents of one version of a workflow use their tools |
| `GET /api/v1/connection-kinds` (of the whole server) | the kinds that can be added here, with the words to ask for one |
| `GET, POST /connections`, `GET, PATCH, DELETE /connections/{id}` | every outside system; `PATCH` gives it another secret or takes it away |
| `GET /connections/{id}/tools`, `GET .../parts`, `POST .../test` | what it offers now, what of it an agent can be given, whether it works |
| `POST /collections/{id}/import` | reads a folder of a volume into knowledge: this server's own, or a connection's (`connection_id`) |

## 12. Connections and add-ons
```rust
pub trait ConnectionKind: Send + Sync {                  // Loamz Data, MCP
    fn about(&self) -> &'static About;                   // its name, and the words to ask a person for a connection
    fn claims(&self, address: &str) -> bool;             // "this address is mine": no second way to the same system
    async fn check(&self, new: &NewAddress<'_>) -> Result<String>;            // before it is saved, and on "test"
    async fn offers(&self, link: &dyn Link) -> Result<Vec<ToolSpec>>;         // its tools now
    async fn tools(&self, connection: &TurnConnection, names: &[&str]) -> Result<Vec<Arc<dyn Tool>>>;
    async fn parts(&self, link: &dyn Link, acting: &ActingAs) -> Result<Vec<Part>>;   // catalogs, for Loamz Data
    fn files(&self) -> Option<&dyn Files>;               // volumes that knowledge can be imported from
    fn events(&self) -> Option<&dyn EventSource>;        // what happens there, as topics here
}
impl Registry {                                          // filled once, at start, by rs/app
    pub fn add_connection_kind(&mut self, kind: Arc<dyn ConnectionKind>);
    pub fn add_document_reader(&mut self, reader: Arc<dyn DocumentReader>);
    pub fn set_web_search(&mut self, engine: Arc<dyn SearchProvider>);
}
```
A new kind of system is one crate, one feature and one line in `rs/app/src/add_ons.rs`; the server and the other add-ons do not change.

- **A connection is read at every use** (`Link::open`): one that was removed or given another secret changes at once, also for a turn that is under way.
- **Names.** A tool is called after its connection: `loamz-data.query`, `mcp.github.open_issue`. A kind that a workspace has once needs no second name. An agent's parts are kept under the same prefix: `connections: {"loamz-data": ["<catalog>"]}`. Of a part it was not given it sees nothing.
- **As whom.** `ActingAs::Person` carries the live sign-in, which Loamz Data exchanges at each call for one of its own. `ActingAs::Service` means that nobody is here: the connection's secret is used. Without one the tool says so, and nothing is read.
- **Secrets.** Every new secret gets a new place in the vault and the old one is destroyed after the change is saved, so a failure in between never leaves a connection with the wrong secret.
- **Who may.** Loamz Data is connected by admins. An MCP server is added by whoever may build, and changed by them or an admin. Everyone in the workspace sees the list; the address only whoever may change it.
- **Volumes** are written `<volume>` for this server's own and `<connection>/<volume>` for a connection's. Whoever asks for a passage is checked again where its file is.
- **In a frame of Loamz Data,** the console is given the id of a workspace there and shows the one of ours that is connected to it (`GET /workspaces?connected_kind=loamz-data&connected_address=...`).

## 13. Finding passages
A question is asked of a collection twice, by its words (BM25) and by its meaning (cosine), and the two rankings become one (`hybrid`). How passages are found is behind `PassageIndex`; `Knowledge::open` picks the way when the server starts.

| | Where | Reads |
|---|---|---|
| `Indexed` | PostgreSQL with pgvector 0.7 or newer | only the passages that may be among the best |
| `Scan` | any database | the whole collection, as a stream |

Both give the same answer (`crates/stores/tests/it/search.rs` compares them).

- **The index is made from `chunks`** and can be made again from it: `passage_words` (a GIN index over the words, cut up by us, so both ways know the same words) and `passage_vectors`. They are not among the migrations, because SQLite cannot have them. Passages kept before there was an index are added at the start, about a minute for 50,000.
- **Every vector is compared.** An approximate index (HNSW) would miss passages, above all when a person may read only some of the files, and needs several times the memory. The vectors are kept with 16 bits a number, so two passages that differ after the fourth digit may change places.
- **Words that are almost everywhere** (in more than a quarter of the passages) are left out of a question from 1,000 passages on, unless it has no other word that is found.
- **Who may read what** is worked out here, from the files the person can see, and goes into the query. Each passage found is checked once more before its text is given.
- **The planner** must not see the words of a question: it would leave the index, because it does not know what reading the words of every passage costs.

Measured on 2026-12-13 with `crates/stores/examples/search.rs`, 54,000 passages of 1,536 numbers, PostgreSQL 19 on a laptop: half of the searches take under 0.22 s with the index and 1.0 s without.
