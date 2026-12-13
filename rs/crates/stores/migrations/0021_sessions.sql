-- What the call of a model that is under way may cost, and what the task has used.
ALTER TABLE tasks ADD COLUMN reserved BIGINT NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN input_tokens BIGINT NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN output_tokens BIGINT NOT NULL DEFAULT 0;

-- An agent's session: a conversation with a person, or an agent that works by itself. What has to happen next is in `operations` and
-- `unread`; what was said is in `session_messages`; a summary shortens only what the model is shown.
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    agent TEXT NOT NULL,
    -- Which one of this agent's sessions: for an ordered event its key, otherwise anything unique.
    key TEXT NOT NULL,
    kind TEXT NOT NULL,
    owner TEXT NOT NULL,
    title TEXT NOT NULL,
    pinned TEXT NOT NULL,
    notes TEXT NOT NULL,
    summary TEXT NOT NULL,
    -- The summary tells everything up to this message.
    summary_to BIGINT NOT NULL,
    -- 0: nothing, 1: answers of tools, 2: something from outside.
    unread BIGINT NOT NULL,
    created_ms BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL,
    UNIQUE (workspace, agent, key)
);
CREATE INDEX sessions_by_owner ON sessions (workspace, owner, updated_ms);

CREATE TABLE session_messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    seq BIGINT NOT NULL,
    role TEXT NOT NULL,
    cause TEXT NOT NULL,
    body TEXT NOT NULL,
    calls TEXT NOT NULL,
    call_id TEXT NOT NULL,
    failed BIGINT NOT NULL,
    task_id TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    UNIQUE (session_id, seq)
);

-- Why an agent wakes up. The same reason counts once: `origin` says which it is.
CREATE TABLE wakes (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    origin TEXT NOT NULL,
    cause TEXT NOT NULL,
    trigger_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    body TEXT NOT NULL,
    due_ms BIGINT NOT NULL,
    taken_ms BIGINT NOT NULL,
    UNIQUE (session_id, origin)
);
CREATE INDEX wakes_waiting ON wakes (session_id, due_ms) WHERE taken_ms = 0;

-- Every tool call, exactly as it is run.
CREATE TABLE operations (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    -- The message that asked for it, and its place there.
    seq BIGINT NOT NULL,
    place BIGINT NOT NULL,
    call_id TEXT NOT NULL,
    tool TEXT NOT NULL,
    arguments TEXT NOT NULL,
    tool_hash TEXT NOT NULL,
    recovery TEXT NOT NULL,
    standing TEXT NOT NULL,
    tries BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL
);
CREATE INDEX operations_open ON operations (session_id, seq, place) WHERE standing <> 'done';

-- What a person has to decide.
CREATE TABLE approvals (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    operation_id TEXT NOT NULL REFERENCES operations (id) ON DELETE CASCADE,
    question TEXT NOT NULL,
    state TEXT NOT NULL,
    decided_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    decided_ms BIGINT NOT NULL
);
CREATE INDEX approvals_waiting ON approvals (workspace, created_ms) WHERE state = 'waiting';

-- What wakes a session again and again: a schedule or a topic.
CREATE TABLE triggers (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    topic TEXT NOT NULL,
    cron TEXT NOT NULL,
    zone TEXT NOT NULL,
    body TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL
);
CREATE INDEX triggers_by_topic ON triggers (workspace, topic);
CREATE INDEX triggers_by_session ON triggers (session_id);

-- An event is kept once, however many sessions it wakes.
CREATE TABLE events (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    topic TEXT NOT NULL,
    origin TEXT NOT NULL,
    body TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    UNIQUE (workspace, topic, origin)
);

-- Tokens used, per five minutes.
CREATE TABLE token_usage (
    workspace TEXT NOT NULL,
    slot_ms BIGINT NOT NULL,
    input_tokens BIGINT NOT NULL,
    output_tokens BIGINT NOT NULL,
    PRIMARY KEY (workspace, slot_ms)
);
