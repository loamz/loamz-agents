-- One row per workspace that every audited change locks first and holds until it commits. Changes in a workspace therefore happen one
-- after another: the audit chain takes its next number from the one before, and a check made inside a change (is a run going, is the
-- budget spent) is still true when it commits. Different workspaces do not wait for each other.
CREATE TABLE workspace_locks (
    workspace TEXT PRIMARY KEY,
    changes BIGINT NOT NULL
);
