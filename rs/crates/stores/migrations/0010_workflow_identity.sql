-- The identity a workspace's workflows act as when they read data: a Data service principal's token, kept in the vault; only where it is
-- kept is here. A person starts a workflow, but a run goes on without them, so what it reads is what this principal was granted.
CREATE TABLE workflow_identities (
    workspace TEXT PRIMARY KEY,
    secret_ref TEXT NOT NULL,
    set_by TEXT NOT NULL,
    updated_ms BIGINT NOT NULL
);

-- A workflow reads as that identity only once an admin has approved that exact version of it, with the versions of its agents as they
-- were then: otherwise anyone who may build could write an agent that reads whatever the identity was granted. A new version of the
-- workflow starts unapproved; a change to an agent does not reach an approved version.
CREATE TABLE workflow_data_approvals (
    workflow_id TEXT NOT NULL REFERENCES workflows (id) ON DELETE CASCADE,
    version BIGINT NOT NULL,
    agents TEXT NOT NULL,
    approved_by TEXT NOT NULL,
    approved_ms BIGINT NOT NULL,
    PRIMARY KEY (workflow_id, version)
);
