# Showing Agents inside another app

Loamz Data and Loamz Chat show this console in a frame. There is one console: the host chooses the place, the person and the colours, and everything inside the frame is the same as on its own site.

## Allow the host

List the addresses that may frame the console in `LOAMZ_AGENTS_FRAME_ORIGINS`, for example `https://chat.example.com,https://*.data.example.com`. Any other page is refused by the browser, and a token from it is ignored.

## What the two say to each other

Messages go through `postMessage`. Each side checks the other's address and window before it listens.

| From | Message | Means |
|---|---|---|
| Console | `{ loamz: "agents-ready" }` | It is open and waits for a sign-in |
| Host | `{ loamz: "agents-token", token, workspace?, dark?, tokens? }` | Who is signed in. Sent after `agents-ready`, and again when the token is renewed or the theme changes |
| Console | `{ loamz: "agents-place", place }` | Where the person is now, such as `/agents?id=…` |
| Host | `{ loamz: "agents-go", place }` | Go there |
| Console | `{ loamz: "agents-sign-out" }` | The person asked to sign out |

- `token` is an access token with the audience of the Agents server.
- `workspace` is the host's own id of a workspace. The console shows the workspace that is connected to it. Without it, the person chooses.
- `dark` and `tokens` (the host's colours, by name) make the frame look like the page around it.

## The address

The host loads the frame once, at the place its own address names, and keeps its address in step from then on:

- On `agents-place`, it **replaces** its current address. The move already made an entry in the browser's history, so Back works, and a reload or a shared link opens the same place.
- When the person uses the host's own menu, it makes an entry itself and sends `agents-go`. The console then moves without making a second one.

The host's side is one file, `agentsConsole.ts`, the same in loamz-data and loamz-chat.
