-- A workflow belongs to a workspace; every save of its definition is a version that never changes, one of them published. A run keeps a
-- copy of the definition it started with, so deleting or changing the workflow does not change what is running.
CREATE TABLE workflows (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    published_version BIGINT NOT NULL,
    created_ms BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL,
    UNIQUE (workspace, name)
);

CREATE TABLE workflow_versions (
    workflow_id TEXT NOT NULL REFERENCES workflows (id) ON DELETE CASCADE,
    version BIGINT NOT NULL,
    definition TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    PRIMARY KEY (workflow_id, version)
);

CREATE TABLE workflow_runs (
    id TEXT PRIMARY KEY,
    workflow_id TEXT NOT NULL,
    workflow_name TEXT NOT NULL,
    version BIGINT NOT NULL,
    workspace TEXT NOT NULL,
    started_by TEXT NOT NULL,
    definition TEXT NOT NULL,
    input TEXT NOT NULL,
    state TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    finished_ms BIGINT NOT NULL
);
CREATE INDEX workflow_runs_by_person ON workflow_runs (workspace, started_by, created_ms);
CREATE INDEX workflow_runs_by_state ON workflow_runs (state);

-- Where each step of a run has got to. A step is taken by compare-and-set (pending to running) with a lease, so two servers never
-- run one step, and a step whose server was lost goes back to pending when its lease runs out.
CREATE TABLE workflow_steps (
    run_id TEXT NOT NULL REFERENCES workflow_runs (id) ON DELETE CASCADE,
    step_id TEXT NOT NULL,
    state TEXT NOT NULL,
    output TEXT NOT NULL,
    error TEXT NOT NULL,
    attempt BIGINT NOT NULL,
    lease_until BIGINT NOT NULL,
    decided_by TEXT NOT NULL,
    updated_ms BIGINT NOT NULL,
    PRIMARY KEY (run_id, step_id)
);
