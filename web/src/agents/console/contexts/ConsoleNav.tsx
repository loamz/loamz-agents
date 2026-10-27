import { createContext, useContext } from "react";

/** Places the chat app added to the console's sidebar (the original console does not know about them). */
export type ConsoleNav = { openMarketplace?: () => void; marketplaceOpen: boolean };
export const ConsoleNavContext = createContext<ConsoleNav>({ marketplaceOpen: false });
export const useConsoleNav = () => useContext(ConsoleNavContext);
