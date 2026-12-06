-- What a workspace may spend: tokens over a rolling 30 days. A run reserves some when it starts and settles to what it used when it
-- ends, in the same transactions that open and close it, so the limit holds however many servers answer at once.
CREATE TABLE budgets (
    workspace TEXT PRIMARY KEY,
    tokens BIGINT NOT NULL,
    set_by TEXT NOT NULL,
    updated_ms BIGINT NOT NULL
);

ALTER TABLE runs ADD COLUMN reserved_tokens BIGINT NOT NULL DEFAULT 0;
