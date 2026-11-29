-- How far each workspace's feed of Data events has been read. Kept only while something there listens, so listening again later does
-- not replay what happened in between.
CREATE TABLE event_cursors (
    workspace TEXT PRIMARY KEY,
    cursor TEXT NOT NULL,
    updated_ms BIGINT NOT NULL
);
