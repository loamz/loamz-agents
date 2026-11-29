CREATE TABLE collections (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    UNIQUE (workspace, name)
);

CREATE TABLE documents (
    id TEXT PRIMARY KEY,
    collection_id TEXT NOT NULL REFERENCES collections (id) ON DELETE CASCADE,
    source TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    volume TEXT NOT NULL,
    file_path TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    UNIQUE (collection_id, volume, source)
);

CREATE TABLE chunks (
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    position BIGINT NOT NULL,
    text TEXT NOT NULL,
    embedding BYTEA NOT NULL,
    model TEXT NOT NULL,
    PRIMARY KEY (document_id, position)
);

ALTER TABLE agent_versions ADD COLUMN knowledge TEXT NOT NULL DEFAULT '[]';
