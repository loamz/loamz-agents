# Tool servers

Agents get new abilities from **tool servers**: programs that speak the Model Context Protocol (MCP) and offer tools such
as "show my positions" or "summarise my mail". You connect a server to a deployment; you then decide, agent by agent,
which of its tools that agent may use. Anything risky waits for a person's approval.

## Allow the host
The operator lists the hosts a connection may point at: `LOAMZ_AGENTS_MCP_HOSTS`, comma separated (for example `desk.example.com`). A
connection must use `https` on port 443, a host from that list, and no user name, password, query or fragment. With no list,
no connection can be made. The server resolves the host itself and refuses private addresses.

## Connect a server
In a workspace, a builder adds it in the console under **Marketplace, Connectors**, or creates a connection
through the API (`POST /api/v1/workspaces/{ws}/connections`):

```json
{"kind": "mcp", "name": "desk", "address": "https://desk.example.com/mcp", "secret": "…"}
```

| Field | Meaning |
| --- | --- |
| `name` | letters, numbers, dash or underscore; prefixes the server's tools as `mcp.desk.status`, so servers cannot collide |
| `address` | the server's MCP endpoint (streamable HTTP) |
| `secret` | optional; sent as `Authorization: Bearer <secret>`. Write-only: it is kept in `OpenBao` and never returned. `PATCH .../connections/{id}` replaces it |

Secrets need a vault: set `LOAMZ_AGENTS_OPENBAO_ADDR` (and `_MOUNT`, and a login by `_TOKEN_FILE` or `_ROLE_ID` with
`_SECRET_ID_FILE`). Without one, creating a connection with a secret answers 503. `POST .../connections/{id}/test` checks that
the server answers; `GET .../connections/{id}/tools` lists what it offers.

## Give an agent its tools
Create or edit an agent and list the tool names in `tools`, for example `["mcp.desk.status"]`. `GET /api/v1/workspaces/{ws}/tools`
lists everything on offer, connection tools included. Names that do not exist are refused, and an agent takes at most 32 tools.

- An agent gets **only** the tools it names.
- Tools are found when a run starts: a server that is down is left out of the list and has its own `test` route.

## Trust model
A tool server is code the platform does not control. It receives the arguments of the calls an agent makes and the connection's
secret, and nothing else; it is not given the caller's identity. Connections belong to a workspace, so everyone who may use
the workspace's agents can reach them. Run a tool server per tenant, or make the server itself single-purpose, when callers must
be kept apart. Require its token.

## Write one
Any MCP server works. With the Python SDK:

```python
from mcp.server.fastmcp import FastMCP

mcp = FastMCP("desk", host="0.0.0.0", port=8765)


@mcp.tool()
def status() -> str:
    """Where things stand."""
    return "all good"


mcp.run(transport="streamable-http")
```

`loamz-solutions` ships a ready-made server (`loamz-solutions serve`) for mail triage, paper trading and a data concierge, and a
guide to building your own solution on the same kit.
