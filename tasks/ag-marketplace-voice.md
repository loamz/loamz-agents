# Marketplace and voice in the Agents console (Antigravity)

Branch `task/ag-market` from `task/agents-rust` (it has the server side). Work only in `web/`. Keep the old look: port the old Marketplace screen and the mic/speaker controls from Loamz Chat's bundled console (`loamz-chat`, `web/`), change only the API calls. Side-by-side screenshots against that old console, light and dark. Do not redesign.

API (all under `/api/v1/workspaces/{ws}`, types are in `web/src/lib/api-types.ts`):
- `GET /marketplace?kind&category&q&sort`, `GET /marketplace/{item}` (skills carry their instructions only here).
- `GET /me/installs`, `PUT|PATCH|DELETE /me/installs/{item}`: the consent sheet sets read/write/delete as allow/ask/block; writing and deleting start as ask. An item with `needs` is refused with 400: show its message, no sign-in flow.
- `POST /audio/transcriptions?filename=&language=` (raw bytes body, at most 25 MiB) returns `{text}`; `POST /audio/speech` `{text, voice?, format?}` streams audio; `POST /audio/realtime-sessions` returns a short-lived `client_secret` for the browser's own live session.

Do: a Marketplace screen in the sidebar (cards, search, kind and category filters, detail, install/consent, "Installed" tab, plugin installs bundle items); a mic button in the chat message box that records, transcribes and fills the box; a speak button on assistant messages. Agent templates stay where they are.
Leave out: the live (realtime) call screen unless it is small; pinning; "Describe it".
Gate: `pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build`; add tests for the install-choice logic. Report what you did not verify. Do not push.
