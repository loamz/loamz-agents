-- An agent that works by itself is called what it is.
UPDATE sessions SET kind = 'always_on' WHERE kind = 'named';
-- Who may write to an always-on agent and read it: its owner and the admins ('owner'), or every member ('workspace').
ALTER TABLE sessions ADD COLUMN audience TEXT NOT NULL DEFAULT 'owner';
-- 1: nothing wakes it; what would have woken it waits until it is switched on again.
ALTER TABLE sessions ADD COLUMN paused BIGINT NOT NULL DEFAULT 0;
-- The agent version an admin let use its tools as the workspace's identity, and who did; 0 when none.
ALTER TABLE sessions ADD COLUMN approved_version BIGINT NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN approved_by TEXT NOT NULL DEFAULT '';
-- A request of another agent: the session that asked, how many requests deep it is, and when the answer went back.
ALTER TABLE wakes ADD COLUMN sender TEXT NOT NULL DEFAULT '';
ALTER TABLE wakes ADD COLUMN hops BIGINT NOT NULL DEFAULT 0;
ALTER TABLE wakes ADD COLUMN answered_ms BIGINT NOT NULL DEFAULT 0;
CREATE INDEX wakes_unanswered ON wakes (session_id) WHERE sender <> '' AND answered_ms = 0;
