-- Work that a server does: a turn of an agent, a step of a workflow, a file of an import. One row for each, and one way to take it,
-- keep hold of it, stop it and end it. Finished rows are the history; the partial indexes keep them out of every look for work.
CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    -- One at a time in a line: a session's id, or the task's own id when nothing has to wait for it.
    line TEXT NOT NULL,
    lane TEXT NOT NULL,
    state TEXT NOT NULL,
    -- Goes up each time a server takes it: what an earlier owner still wants to save is refused.
    generation BIGINT NOT NULL,
    server TEXT NOT NULL,
    lease_ms BIGINT NOT NULL,
    due_ms BIGINT NOT NULL,
    stop BIGINT NOT NULL,
    lost BIGINT NOT NULL,
    -- Whose sign-in it needs (empty: it acts as a service), and the only server that has it (empty: any server will do).
    person TEXT NOT NULL,
    bound TEXT NOT NULL,
    pinned TEXT NOT NULL,
    reason TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    started_ms BIGINT NOT NULL,
    finished_ms BIGINT NOT NULL
);
CREATE UNIQUE INDEX tasks_one_running ON tasks (line) WHERE state = 'running';
CREATE UNIQUE INDEX tasks_one_queued ON tasks (line) WHERE state = 'queued';
CREATE INDEX tasks_queue ON tasks (lane, workspace, due_ms) WHERE state = 'queued';
CREATE INDEX tasks_leases ON tasks (lease_ms) WHERE state = 'running';

-- The servers that run tasks, and when each last said it was alive.
CREATE TABLE servers (
    id TEXT PRIMARY KEY,
    seen_ms BIGINT NOT NULL
);
