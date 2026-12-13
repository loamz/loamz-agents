import { type MarketTab } from "./installLogic";

export type Scope = "discover" | "installed";

export const ALL_CATEGORIES = "__all__";

export const TABS: { id: MarketTab; label: string }[] = [
  { id: "skills", label: "Skills" },
  { id: "tools", label: "Tools" },
  { id: "connectors", label: "Connectors" },
  { id: "plugins", label: "Plugins" },
  { id: "agents", label: "Agent templates" },
];

export const words: Record<MarketTab, { find: string; empty: string; none: string }> = {
  skills: {
    find: "Search skills",
    empty: "You have not added any skills yet.",
    none: "No skills match.",
  },
  tools: {
    find: "Search tools",
    empty: "You have not added any tools yet.",
    none: "No tools match.",
  },
  connectors: {
    find: "Search connectors",
    empty: "You have not added any connectors yet.",
    none: "No connectors match.",
  },
  plugins: {
    find: "Search plugins",
    empty: "You have not added any plugins yet.",
    none: "No plugins match.",
  },
  agents: {
    find: "Search agent templates",
    empty: "Templates open directly in the new agent form.",
    none: "No agent templates match.",
  },
};
