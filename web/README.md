# Loamz Agents web

The agent console: conversations, files and artifacts, tool approvals, plans and voice, against the Agents API.

- `pnpm install && pnpm dev` (port 5174; `AGENTS_URL` names the server, default `http://127.0.0.1:8000`).
- Sign-in is Keycloak's: `VITE_OIDC_AUTHORITY`, `VITE_OIDC_CLIENT`.
- Another application may frame it: list its origins in `VITE_HOST_ORIGINS` (comma separated, `https://*.example.com` for one name).
  The frame says `{loamz: "agents-ready"}`; the host answers `{loamz: "agents-token", token, workspace, dark}` and again whenever the
  token is renewed. With `workspace`, conversations and agents are that workspace's only.
