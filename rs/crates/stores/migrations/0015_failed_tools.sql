-- A tool's answer says whether the call succeeded, so a conversation read again shows what happened.
ALTER TABLE messages ADD COLUMN failed BIGINT NOT NULL DEFAULT 0;
