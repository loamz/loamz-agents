-- A message can carry the tool calls the assistant made (as JSON) or say which call it answers.
ALTER TABLE messages ADD COLUMN calls TEXT NOT NULL DEFAULT '[]';
ALTER TABLE messages ADD COLUMN call_id TEXT NOT NULL DEFAULT '';
ALTER TABLE threads ADD COLUMN agent_id TEXT NOT NULL DEFAULT '';

-- An agent belongs to a workspace; its name is unique there. Every save of its definition is a new, unchangeable version; the
-- published one is what other people in the workspace talk to.
CREATE TABLE agents (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    published_version BIGINT NOT NULL,
    created_ms BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL,
    UNIQUE (workspace, name)
);

CREATE TABLE agent_versions (
    agent_id TEXT NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    version BIGINT NOT NULL,
    instructions TEXT NOT NULL,
    tools TEXT NOT NULL,
    catalogs TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    PRIMARY KEY (agent_id, version)
);

-- Which version of which agent answered a run.
ALTER TABLE runs ADD COLUMN agent_id TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN agent_version BIGINT NOT NULL DEFAULT 0;
