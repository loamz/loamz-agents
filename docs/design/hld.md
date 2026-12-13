# High-level design

How Loamz Agents runs work, and why it is built this way. The details are in [the low-level design](lld.md).

## 1. Layers
```
   Chat        Always-on agents        Workflows         Imports
     |                |                    |                |
     +-------+--------+                    |                |
             v                             v                v
  +--------------------+        +------------------+  +-----------------+
  |  AGENT LOOP        |<-------|  GRAPH           |  |  BATCH          |
  |  one at a time     | agent  |  ready steps run |  |  files run      |
  |  per session       | steps  |  side by side    |  |  side by side   |
  +---------|----------+        +--------|---------+  +--------|--------+
            +----------------------------+---------------------+
                                         v
  +---------------------------------------------------------------------+
  |  RUNTIME     queue and timers | places and fairness | ownership      |
  |              deadlines | stop | recovery | token accounting          |
  +---------------------------------|-----------------------------------+
                                    v
                     PostgreSQL (SQLite for development)
```
The runtime knows nothing about agents. Each way of working keeps its own rules: an agent session is strictly one thing at a time, a graph runs its ready steps in parallel, an import runs many files in parallel. It is one Rust program, 1 to n copies.

## 2. What wakes an agent
A **session** is one agent with its own inbox, history and notes. A chat is a session with a person; an always-on agent is a named session. The agent's definition is fixed configuration that any number of sessions share.

| Wake-up | Example | Due |
|---|---|---|
| Message | a person writes in chat | now |
| Schedule | every day at 09:00, in the owner's time zone | next 09:00 |
| Once | the agent decides "check again on Friday" | Friday |
| Event | a file arrived, an order was created | now |
| Request | another agent or a workflow asks something | now |
| Answer | an approval was given, a reply came back | now |

The same wake-up counts once. If the server was down at 09:00, it runs once when it is back.
```
          a wake-up is due
 ASLEEP --------------------> IN LINE
   ^                            | a place is free
   | inbox empty                v
   +------------------------ WORKING <--+ each step saved
                              |   +-----+
        needs an answer       |        server lost: another continues
 WAITING <--------------------+        from the last saved step
   | the answer wakes it
   +--> IN LINE                PAUSED: by a person, by the budget, or unsure
                               whether an outside action happened
```

## 3. Three kinds of communication

| | Command | Event | Request and reply |
|---|---|---|---|
| Means | "do this" | "this happened" | "do this and tell me" |
| To | one named agent or workflow | every listener | one agent; the answer comes back once |
| Delivered | once | once per listener | once each way |
| Allowed if | sender may use the target | sender may publish; listener may read the topic | sender is in the target's audience |
| If it fails | sender sees why | that listener shows it; others are not affected | the reply says it failed |

**Order:** events with the same key (invoice 42) are handled in order; different keys run side by side. The key picks the session, or the line a workflow run waits in.

## 4. Three kinds of state
```
 EXECUTION STATE     open operations, approvals, what is next    exact, saved, never summarised
 CONVERSATION        everything that was said                    complete, what people see
 MODEL CONTEXT       what we send to the model this time         limited, rebuilt each time
```
What happens next is decided only from execution state. An approval given two days and one summary later still runs exactly what was approved.

## 5. A chat message, start to end
```
 Browser          API + runtime                 Database          Model / tools
   | message (id)   |                              |                   |
   |--------------->| may they? any budget?        |                   |
   |                |--- message + task ---------->| one transaction   |
   |<-- accepted ---|                              |                   |
   |   (in line)    | wait for a place             |                   |
   |<-- started ----|--- claim ------------------->|                   |
   |                |------------------------------------ ask -------->|
   |<== live text, from memory ==|<----------------------- text -------|
   |                |--- save reply -------------->|                   |
   |                |------------------------------------ call ------->|
   |                |--- save result ------------->|<---- answer ------|
   |<-- finished ---|--- finish ------------------>|                   |
```

## 6. Scale

| At full load | Now: 2 ARM cores, 768 MB | One cell: 3 servers, 1 PostgreSQL |
|---|---|---|
| People / always-on agents | 500 / 500 | 10,000 / 10,000 |
| **Turns live at once** | **100** | **1,000** |
| Turns finished a second | 5 | 50 |
| Database transactions a second | 40 | 400 |
| Tokens a minute | 6 million | 60 million |
| Text events a second | 2,500 | 25,000 |

One turn = 20 seconds, 3 model calls, 20,000 tokens, 8 transactions (audit included). About 350,000 turns a day are expected in a full cell, so full load is a peak, not the average. Past one cell, add cells; a workspace lives in one.

**Promises, measured separately**

| Stage | Promise |
|---|---|
| Accepted: saved and confirmed | under 100 ms p95 |
| In line: waiting for a place | under 1 s p95 below full load; the person sees "waiting"; gives up after 60 s |
| Working: delay we add before text shows | under 50 ms p95 |
| Due wake-up to start, when a place is free | under 2 s p95 |
| After a server dies | continued within 20 s |

**Measured** on 2026-12-12 with `crates/stores/examples/load.rs`: one server and PostgreSQL 17 on a laptop, a pretended model, 110,000 sessions at rest in the database. To be repeated on the real machine before the first deploy.

| What | Result |
|---|---|
| Accepted | 3 ms p95, 1,000 chats in 10 s |
| In line, with a place free | 6 ms p50; about 190 ms p95 while another workspace has 100,000 wake-ups to work off |
| 600 turns live at once | about 190 transactions a second |
| 100,000 sessions asleep, 10,000 waiting for a person | 5 and 10 transactions a second in two runs; 5 with an empty database |
| 100,000 wake-ups in one workspace | worked off in 24 s |
| A server killed in the middle of its turns | taken over after 15 to 16 s, no step lost or doubled |

The model provider's tokens per minute is the first limit we hit. So admission has four levels, and chat always keeps places of its own:
```
 whole server --> workspace --> model provider --> tool or Python sandbox
```

## 7. Core and add-ons
```
 rs/crates (core) ---> rs/crates/integration (contract) <--- rs/integrations/
                                                             loamz-data | mcp | exa | document-reader
```
The core never imports an add-on; only the program (`rs/app`) names them, and it also builds with none. Agents always keeps its own workspaces, members and files. An admin links a workspace to Loamz Data, which still checks every read. An add-on offers only what it has: a kind of connection (its tools, files and events), a document reader or web search.

## 8. One way to do each thing
**The rule:** one door for each job, any engine behind it. Choice is welcome (R2, RustFS or a folder); two ways to reach the same thing are not.

| Job | The one way | Choices behind it | What goes |
|---|---|---|---|
| Run work | a task | agent, step, import | four job systems |
| Talk to an agent | `/sessions` | chat, always-on | `/threads` beside it |
| Read live text | one stream per open session | same or another server | the second stream that sending a message opens today |
| Say when something starts | a trigger | schedule, event | separate trigger routes per kind |
| Decide an approval | `/approvals` | agent action, workflow step | the workflow-only decision route |
| Stop work | `stop` | any task or workflow run | "cancel" beside "stop" |
| Attach an outside system | Connections, one list | Loamz Data, MCP, later others | separate "integrations", MCP and identity pages |
| Keep Agents' own files | one storage setting | folder now; R2, RustFS or any S3 later | - |
| Add to knowledge | import a file | reader, search engine | the separate "add text" route; pasted text is saved as a file first |
| Save state | the SQL store | SQLite, PostgreSQL | no extra in-memory version |

**The same thing cannot be attached twice:**
- Each kind of connection has one home: set by the operator for the whole server (models, reader, web search, sandbox, file storage) or added in a workspace (Loamz Data, MCP). Never both.
- One address is connected once per workspace. An MCP address that an add-on already handles is refused, with a pointer to that add-on.
- Agents offers no "connect a bucket" in a workspace. A bucket in Loamz Data is reached only through Loamz Data, so its permissions cannot be walked around.

## 9. Decisions

| Question | Choice | Why not the other |
|---|---|---|
| What is shared | the runtime, not the way of working | one model for all would bend workflows and imports to fit chat |
| Where an agent lives | rows in the database | in memory it is lost on restart; Temporal or Restate is a second server for every customer |
| Queue and timers | one `tasks` table with a due time | Kafka, NATS or Redis: more to run, not needed at this rate |
| Wake-up signal | in-process, plus PostgreSQL `LISTEN/NOTIFY`, 5-second sweep | polling twice a second, as today |
| Live text | memory; another server forwards to the one working | saving it adds several times more writes |
| Repeats | work may run twice, its result saves once; each tool says how to recover | nobody can promise "once" for outside systems |
| Finding passages | an index in PostgreSQL (pgvector) that compares every vector | an approximate index misses passages; a search server is one more thing to run |
| Shape | one program, n copies | microservices: more to deploy, no gain at this size |
