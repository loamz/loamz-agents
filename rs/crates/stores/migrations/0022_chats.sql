-- Conversations move to the tables that every agent uses. Each keeps its id and what was said in it. Its runs become tasks, and what
-- they used is added up per five minutes. The events of runs that are over are not kept any more: what matters of them was said.
ALTER TABLE session_messages ADD COLUMN files TEXT NOT NULL DEFAULT '[]';
ALTER TABLE wakes ADD COLUMN files TEXT NOT NULL DEFAULT '[]';
-- The server where a conversation is worked on and watched, and where the other servers reach it.
ALTER TABLE sessions ADD COLUMN home TEXT NOT NULL DEFAULT '';
ALTER TABLE servers ADD COLUMN address TEXT NOT NULL DEFAULT '';
CREATE INDEX tasks_by_line ON tasks (line, created_ms);

INSERT INTO sessions (id, workspace, agent, key, kind, owner, title, pinned, notes, summary, summary_to, unread, created_ms, updated_ms)
SELECT id, workspace, agent_id, id, 'chat', owner, title, '', '', '', 0, 0, created_ms, updated_ms FROM threads WHERE owner <> 'erased';

INSERT INTO session_messages (id, session_id, seq, role, cause, body, calls, call_id, failed, task_id, created_ms, files)
SELECT m.id, m.thread_id, m.seq, m.role, CASE WHEN m.role = 'user' THEN 'message' ELSE 'agent' END, m.body, m.calls, m.call_id, m.failed, m.run_id, m.created_ms, m.files
FROM messages m JOIN sessions s ON s.id = m.thread_id;

INSERT INTO tasks (id, workspace, kind, subject, line, lane, state, generation, server, lease_ms, due_ms, stop, lost, person, bound, pinned, reason, created_ms, started_ms, finished_ms, reserved, input_tokens, output_tokens)
SELECT r.id, t.workspace, 'agent', t.id, t.id, 'chat',
    CASE WHEN r.state = 'completed' THEN 'done' WHEN r.failure = 'stopped' THEN 'stopped' ELSE 'failed' END,
    1, '', 0, r.started_ms, 0, 0, t.owner, '', '',
    CASE WHEN r.state = 'running' THEN 'the server stopped before it finished' ELSE r.failure END,
    r.started_ms, r.started_ms, CASE WHEN r.finished_ms = 0 THEN r.started_ms ELSE r.finished_ms END, 0, r.input_tokens, r.output_tokens
FROM runs r JOIN threads t ON t.id = r.thread_id;

INSERT INTO token_usage (workspace, slot_ms, input_tokens, output_tokens)
SELECT t.workspace, r.started_ms - r.started_ms % 300000, CAST(SUM(r.input_tokens) AS BIGINT), CAST(SUM(r.output_tokens) AS BIGINT)
FROM runs r JOIN threads t ON t.id = r.thread_id GROUP BY t.workspace, r.started_ms - r.started_ms % 300000;

DROP TABLE run_events;
DROP TABLE messages;
DROP TABLE runs;
DROP TABLE threads;
ALTER TABLE session_messages RENAME TO messages;
