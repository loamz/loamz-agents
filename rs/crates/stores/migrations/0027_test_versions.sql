-- The agent version a person tries out in a conversation; 0 follows the published version.
ALTER TABLE sessions ADD COLUMN version BIGINT NOT NULL DEFAULT 0;
