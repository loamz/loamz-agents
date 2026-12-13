-- A version of an agent put in front of a developer's own customers, through AG-UI. It belongs to the workspace.
CREATE TABLE deployments (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    agent TEXT NOT NULL,
    name TEXT NOT NULL,
    -- 1 when on; it can be on only while an access is approved.
    enabled BIGINT NOT NULL,
    -- Why it is off: '', 'switched_off', 'access_withdrawn' or 'agent_deleted'.
    off_reason TEXT NOT NULL,
    -- What an admin approved, as JSON, and the version that runs; '' and 0 while nothing is approved.
    access TEXT NOT NULL,
    version BIGINT NOT NULL,
    approved_by TEXT NOT NULL,
    approved_ms BIGINT NOT NULL,
    -- 0: no limit of its own.
    tokens_per_day BIGINT NOT NULL,
    messages_per_user_per_hour BIGINT NOT NULL,
    made_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL
);
CREATE INDEX deployments_by_agent ON deployments (workspace, agent);

-- Only a hash of a key is kept: the key itself is shown once.
CREATE TABLE deployment_keys (
    id TEXT PRIMARY KEY,
    deployment TEXT NOT NULL REFERENCES deployments (id) ON DELETE CASCADE,
    hash TEXT NOT NULL UNIQUE,
    last4 TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    last_used_ms BIGINT NOT NULL
);

-- Tokens a deployment used, per five minutes. The workspace's own count is kept apart and stays when a deployment goes.
CREATE TABLE deployment_usage (
    deployment TEXT NOT NULL,
    slot_ms BIGINT NOT NULL,
    input_tokens BIGINT NOT NULL,
    output_tokens BIGINT NOT NULL,
    PRIMARY KEY (deployment, slot_ms)
);

-- The deployment a customer's conversation belongs to; '' for every other session.
ALTER TABLE sessions ADD COLUMN deployment TEXT NOT NULL DEFAULT '';
CREATE INDEX sessions_by_deployment ON sessions (deployment, owner) WHERE deployment <> '';
