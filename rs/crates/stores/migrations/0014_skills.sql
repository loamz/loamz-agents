-- Skill names are unique in a workspace. Saving a version never changes an older version's content.
CREATE TABLE skills (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    published_version BIGINT NOT NULL DEFAULT 0,
    UNIQUE (workspace, name)
);

CREATE TABLE skill_versions (
    skill_id TEXT NOT NULL REFERENCES skills (id) ON DELETE CASCADE,
    version BIGINT NOT NULL,
    description TEXT NOT NULL,
    markdown TEXT NOT NULL,
    PRIMARY KEY (skill_id, version)
);

-- Keep exact references, so later publishes do not change a saved agent version.
ALTER TABLE agent_versions ADD COLUMN skills TEXT NOT NULL DEFAULT '[]';
