-- A passage says which page of its original it starts on, and a message which files were sent with it.
ALTER TABLE chunks ADD COLUMN page BIGINT NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN files TEXT NOT NULL DEFAULT '[]';
