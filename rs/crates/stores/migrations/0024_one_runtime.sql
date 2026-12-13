-- Workflows and imports run as the tasks that agents run as. What the old engines had under way cannot go on there: it ends here, and can
-- be started again.
UPDATE workflow_steps SET state = 'skipped' WHERE state IN ('pending', 'running', 'awaiting_approval');
UPDATE workflow_runs SET state = 'stopped', finished_ms = CASE WHEN finished_ms = 0 THEN created_ms ELSE finished_ms END WHERE state IN ('running', 'cancelled');
UPDATE import_jobs SET state = 'failed', error = 'the server was updated before it finished; import again to continue', finished_ms = heartbeat_ms WHERE state = 'running';
ALTER TABLE import_jobs DROP COLUMN heartbeat_ms;

-- What steps used is counted where everything else is.
INSERT INTO token_usage (workspace, slot_ms, input_tokens, output_tokens)
SELECT w.workspace, s.updated_ms - s.updated_ms % 300000, CAST(SUM(s.tokens) AS BIGINT), 0
FROM workflow_steps s JOIN workflow_runs w ON w.id = s.run_id WHERE s.tokens > 0
GROUP BY w.workspace, s.updated_ms - s.updated_ms % 300000
ON CONFLICT (workspace, slot_ms) DO UPDATE SET input_tokens = token_usage.input_tokens + excluded.input_tokens;
ALTER TABLE workflow_steps DROP COLUMN tokens;
ALTER TABLE workflow_steps DROP COLUMN lease_until;
ALTER TABLE workflow_steps DROP COLUMN attempt;
-- The session in which the step's agent answers; '' for a step that has none.
ALTER TABLE workflow_steps ADD COLUMN session_id TEXT NOT NULL DEFAULT '';
CREATE INDEX workflow_steps_by_session ON workflow_steps (session_id) WHERE session_id <> '';

-- A question is about a call of a tool, about a step of a run, or about a call that a step's agent wants to make.
CREATE TABLE questions (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    operation_id TEXT REFERENCES operations (id) ON DELETE CASCADE,
    run_id TEXT REFERENCES workflow_runs (id) ON DELETE CASCADE,
    step_id TEXT NOT NULL,
    question TEXT NOT NULL,
    -- waiting, approved, refused, or stopped with its run.
    state TEXT NOT NULL,
    decided_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    decided_ms BIGINT NOT NULL
);
INSERT INTO questions (id, workspace, operation_id, run_id, step_id, question, state, decided_by, created_ms, decided_ms)
SELECT id, workspace, operation_id, NULL, '', question, state, decided_by, created_ms, decided_ms FROM approvals;
DROP TABLE approvals;
ALTER TABLE questions RENAME TO approvals;
CREATE INDEX approvals_waiting ON approvals (workspace, created_ms) WHERE state = 'waiting';
CREATE INDEX approvals_by_run ON approvals (run_id) WHERE state = 'waiting';

-- A trigger wakes a session or starts a workflow: one of the two is named.
CREATE TABLE listeners (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    session_id TEXT REFERENCES sessions (id) ON DELETE CASCADE,
    workflow_id TEXT REFERENCES workflows (id) ON DELETE CASCADE,
    topic TEXT NOT NULL,
    cron TEXT NOT NULL,
    zone TEXT NOT NULL,
    body TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL
);
INSERT INTO listeners (id, workspace, session_id, workflow_id, topic, cron, zone, body, created_by, created_ms)
SELECT id, workspace, session_id, NULL, topic, cron, zone, body, created_by, created_ms FROM triggers;
INSERT INTO listeners (id, workspace, session_id, workflow_id, topic, cron, zone, body, created_by, created_ms)
SELECT w.id || '/' || s.topic, s.workspace, NULL, w.id, s.topic, '', '', '', s.created_by, s.created_ms
FROM subscriptions s JOIN workflows w ON w.id = s.actor_key AND w.workspace = s.workspace WHERE s.actor_kind = 'workflow';
DROP TABLE triggers;
DROP TABLE subscriptions;
DROP TABLE mailbox;
ALTER TABLE listeners RENAME TO triggers;
CREATE INDEX triggers_by_topic ON triggers (workspace, topic);
CREATE INDEX triggers_by_session ON triggers (session_id);
CREATE INDEX triggers_by_workflow ON triggers (workflow_id);

-- Who published an event: a person, or '' for a system.
ALTER TABLE events ADD COLUMN sender TEXT NOT NULL DEFAULT '';

-- The open tasks of an import.
CREATE INDEX tasks_open ON tasks (subject) WHERE state IN ('queued', 'running');
