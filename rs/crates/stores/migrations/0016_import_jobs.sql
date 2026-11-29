-- An import of a volume's files into a collection runs after the request that asked for it; this is how far it got.
CREATE TABLE import_jobs (
    id TEXT PRIMARY KEY,
    collection_id TEXT NOT NULL REFERENCES collections (id) ON DELETE CASCADE,
    owner TEXT NOT NULL,
    volume TEXT NOT NULL,
    path TEXT NOT NULL,
    state TEXT NOT NULL,
    total BIGINT NOT NULL,
    done BIGINT NOT NULL DEFAULT 0,
    indexed BIGINT NOT NULL DEFAULT 0,
    unchanged BIGINT NOT NULL DEFAULT 0,
    report TEXT NOT NULL DEFAULT '{}',
    error TEXT NOT NULL DEFAULT '',
    created_ms BIGINT NOT NULL,
    heartbeat_ms BIGINT NOT NULL,
    finished_ms BIGINT NOT NULL DEFAULT 0
);

-- One import of a collection at a time.
CREATE UNIQUE INDEX import_jobs_running ON import_jobs (collection_id) WHERE state = 'running';
