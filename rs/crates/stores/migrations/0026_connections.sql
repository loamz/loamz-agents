-- A connection says what kind of system it leads to; those from before lead to MCP servers. Its address is whatever that kind needs to
-- find the system: a URL, or the id of a workspace in Loamz Data.
ALTER TABLE connections ADD COLUMN kind TEXT NOT NULL DEFAULT 'mcp';
ALTER TABLE connections RENAME COLUMN url TO address;

-- What workflows read as is now the secret of the connection itself. Only a server that kept no workspaces of its own had these.
DROP TABLE workflow_identities;

-- Which parts of a connection an agent may use, by the name in front of the connection's tools. The catalogs of Loamz Data are the first.
ALTER TABLE agent_versions ADD COLUMN connections TEXT NOT NULL DEFAULT '{}';
UPDATE agent_versions SET connections = '{"loamz-data":' || catalogs || '}' WHERE catalogs <> '[]';
ALTER TABLE agent_versions DROP COLUMN catalogs;

-- The tools of Loamz Data carry its name, as those of every connection do.
UPDATE agent_versions SET tools = REPLACE(REPLACE(REPLACE(tools,
    '"query"', '"loamz-data.query"'),
    '"list_tables"', '"loamz-data.list_tables"'),
    '"describe_table"', '"loamz-data.describe_table"');

-- Where reading another system's events has got to, for each connection. Another connection starts anew.
DROP TABLE event_cursors;
CREATE TABLE event_cursors (
    connection_id TEXT PRIMARY KEY,
    cursor TEXT NOT NULL,
    updated_ms BIGINT NOT NULL
);
