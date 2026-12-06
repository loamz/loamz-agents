-- Messages between things in a workspace. A message is a row: sent in the transaction that causes it, claimed with a lease by
-- whoever handles it (so two servers never handle one, and a lost server's messages come back), and kept after it is handled.
-- A topic has no row of its own: who listens to it is the subscriptions, and publishing writes one message per listener.
CREATE TABLE subscriptions (
    workspace TEXT NOT NULL,
    topic TEXT NOT NULL,
    actor_kind TEXT NOT NULL,
    actor_key TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    PRIMARY KEY (workspace, topic, actor_kind, actor_key)
);
CREATE INDEX subscriptions_by_actor ON subscriptions (workspace, actor_kind, actor_key);

CREATE TABLE mailbox (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    to_kind TEXT NOT NULL,
    to_key TEXT NOT NULL,
    from_actor TEXT NOT NULL,
    topic TEXT NOT NULL,
    kind TEXT NOT NULL,
    body TEXT NOT NULL,
    state TEXT NOT NULL,
    attempt BIGINT NOT NULL,
    lease_until BIGINT NOT NULL,
    error TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    updated_ms BIGINT NOT NULL
);
CREATE INDEX mailbox_by_kind ON mailbox (to_kind, state, created_ms);
