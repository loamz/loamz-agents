-- What members are called, as their sign-in last said it. Only people who are in a workspace are kept.
CREATE TABLE people (
    subject TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    -- Only an address their sign-in provider has verified; '' otherwise.
    email TEXT NOT NULL
);

-- People asked into a workspace by their address. They are in it once they sign in with it.
CREATE TABLE invitations (
    workspace TEXT NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    role TEXT NOT NULL,
    invited_by TEXT NOT NULL,
    invited_ms BIGINT NOT NULL,
    PRIMARY KEY (workspace, email)
);
CREATE INDEX invitations_by_email ON invitations (email);
