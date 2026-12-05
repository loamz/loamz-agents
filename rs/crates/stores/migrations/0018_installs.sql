-- What each person switched on from the marketplace. Only that person's rows are ever read or written.
CREATE TABLE installs (
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    item TEXT NOT NULL,
    permissions TEXT NOT NULL,
    enabled BIGINT NOT NULL DEFAULT 1,
    installed_ms BIGINT NOT NULL,
    PRIMARY KEY (workspace, owner, item)
);
