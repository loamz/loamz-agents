-- A workspace may be limited over more than one rolling window: 5 hours, 7 days and 30 days (`span` is '5h', 'week' or 'month').
CREATE TABLE budget_limits (
    workspace TEXT NOT NULL,
    span TEXT NOT NULL,
    tokens BIGINT NOT NULL,
    set_by TEXT NOT NULL,
    updated_ms BIGINT NOT NULL,
    PRIMARY KEY (workspace, span)
);
INSERT INTO budget_limits (workspace, span, tokens, set_by, updated_ms) SELECT workspace, 'month', tokens, set_by, updated_ms FROM budgets;
DROP TABLE budgets;
