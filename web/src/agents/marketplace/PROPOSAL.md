# X19: Marketplace design proposal

For owner review before implementation. These sketches are schematic; final screens use the existing Loamz design system and tokens.

## Decisions

1. **Your tools:** Put **Discover** and **Your tools** as two tabs in Marketplace, rather than adding a second sidebar destination. The sidebar has one Marketplace item. Your tools lists everything the person added, including skills, connectors and agents, grouped by kind. Each row shows **On**, **Off**, or a specific action such as **Connect account** or **Connection needs attention**, plus Manage. Show an attention count beside the Your tools tab only when there is something the person can act on. An empty page says “Nothing added yet” and offers **Explore Marketplace**. Permission changes and removal remain accessible from Manage. The server interface must explicitly support on/off state before a switch can persist; don't pretend that changing local state changes what the runtime can use.
2. **Connectors:** Keep unconfigured connectors visible for discovery, marked **Coming soon** on both card and details, with their Add/Connect action disabled and an explanation that connecting is not available yet. Do not open a consent flow that cannot complete. When configured, show **Connect**; the details and consent name the provider, data recipients and requested permission groups. After the person confirms the choices, initiate the provider sign-in, return to the listing, and show Added only after the server confirms the connection and install. Cancellation or failure leaves it unadded and offers a retry; no fake successful connection. X19's fake catalog models these states without contacting an OAuth provider, and X18 owns real redirects.
3. **Consent:** Each permission row has a plain action description, followed by **Allow**, **Ask each time**, **Block**. A short legend directly above the rows reads: “Allow: it can do this without asking. Ask each time: it waits for your yes. Block: it cannot do this.” Keep write/delete at Ask by default, never Allow. State who receives text and visibly warn for community publishers before the single orange confirmation. No listing is installed before confirmation.
4. **Phone:** Use a full-screen listing page with a Back control, not a stacked bottom sheet: the description, permissions and data recipients stay readable and scrollable at 200% zoom. Search stays at the top of Discover. A **Filters** button opens a sheet containing kind, category and sort, with an active-filter count and Clear filters. Consent opens as a full-height dialog on phones with a pinned action area and a scrollable body. Desktop uses the main area with left filters and a centered dialog.
5. **No matches:** Show “No results for ‘[query]’” (or “No results with these filters” when there is no query), and “Try another search or clear your filters.” Offer **Clear search and filters** only when there is something to clear; preserve the catalog when the query changes. A server error has a different message and **Try again**, so an outage is not mistaken for an empty catalog.

## Sketch 1: desktop discover and Your tools

```text
┌ Agents ──────────┬ Marketplace ─────────────────────────────────────────┐
│ New chat         │ Discover   Your tools  (2 need attention)            │
│ Scheduled        │ [ Search tools, skills, agents and connectors    ]   │
│ Approvals        │                                                      │
│ Notifications    │ Filters           Top                        Show all│
│ ● Marketplace    │ Type              ┌────────────┐  ┌────────────┐     │
│                  │ ○ All             │ Summarize  │  │ Google Drive│     │
│ Recents          │ ○ Skills          │ document ✓ │  │ Connector   │     │
│                  │ ○ Tools           │ Skill  Add │  │ Coming soon │     │
│                  │ ○ Connectors      └────────────┘  └────────────┘     │
│                  │ ○ Agents          Trending                   Show all│
│                  │ Category          New                        Show all│
│                  │ Sort: Recommended                                    │
└──────────────────┴──────────────────────────────────────────────────────┘

Your tools tab:  Google Drive   Connection needs attention    Manage
                 Calculator     On                            Manage
                 Translate      Off                           Manage
```

## Sketch 2: phone listing and consent

```text
┌──────────────────────────┐   ┌──────────────────────────┐
│ ←  Google Calendar       │   │ ←  Allow Calendar?       │
│ Calendar and mail   ✓    │   │                          │
│ By Loamz                 │   │ Allow: no need to ask.   │
│                          │   │ Ask each time: waits     │
│ Helps manage your events │   │ for your yes.            │
│                          │   │ Block: cannot do this.   │
│ What it can do           │   │                          │
│ Read your events    Read │   │ Read your events         │
│ Change events      Write │   │ [Allow | Ask | Block]    │
│                          │   │ Change events            │
│ Who sees your text       │   │ [Allow | Ask | Block]    │
│ Loamz, OpenAI, Google    │   │                          │
│                          │   │ Who sees your text       │
│ [ Connect ]              │   │ Loamz, OpenAI, Google    │
└──────────────────────────┘   │ [ Cancel ]   [ Connect ] │
                               └──────────────────────────┘
```

The illustration depicts a configured connector. An unconfigured connector shows **Coming soon** in place of Connect and cannot advance to consent.

## Implementation boundaries for review

- X19 is sample data only and makes no network or OAuth requests. It exposes `MarketplaceApi` for X18 and keeps fake installation state in memory for the session.
- The current requested interface has no explicit persisted enable/disable operation, and connector authorization is a separate server capability. Before wiring live behavior, Claude must confirm those contracts; X19 will show unavailable controls honestly where its fake API cannot represent the operation.
- No changes to `web/src/design/`, `engine.ts`, crates, authorization or encryption. No new dependencies planned.
