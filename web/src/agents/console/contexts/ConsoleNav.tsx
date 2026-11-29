import { createContext, useContext } from "react";

/** Places the chat app added to the console's sidebar (the original console does not know about them). */
export type ConsoleNav = { openMarketplace?: () => void; marketplaceOpen: boolean };
export const ConsoleNavContext = createContext<ConsoleNav>({ marketplaceOpen: false });
export const useConsoleNav = () => useContext(ConsoleNavContext);

/** The console shown as one agent's conversation (or its form) inside the Chats tab: no menus or address of its own. `path` is
 * what it shows, in the console's own terms (`/agents/<id>`, `/agents/<id>/info` or `/agents/new`); `onNavigate` moves it,
 * and `onClose` leaves for the Chats list. */
export type Embedded = { path: string; onNavigate: (path: string) => void; onClose: () => void } | null;
export const EmbeddedContext = createContext<Embedded>(null);
export const useEmbedded = () => useContext(EmbeddedContext);

/** For the console in the Agents tab: agents are not shown there, so opening one hands over to the Chats tab (`path` as in `Embedded`). */
export type AgentsHost = { openAgent: (path: string) => void } | null;
export const AgentsHostContext = createContext<AgentsHost>(null);
export const useAgentsHost = () => useContext(AgentsHostContext);
