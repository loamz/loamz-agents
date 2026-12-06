-- What a workflow step cost, so a workspace's budget counts the work its workflows do as well as its conversations.
ALTER TABLE workflow_steps ADD COLUMN tokens BIGINT NOT NULL DEFAULT 0;
