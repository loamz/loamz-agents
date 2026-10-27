import type { Choice, Install, Listing, MarketplaceApi, Permissions, Query } from "./api";

const read = { group: "read", label: "Read information", default: "allow" } as const;
const write = { group: "write", label: "Change information", default: "ask" } as const;
const remove = { group: "delete", label: "Delete information", default: "ask" } as const;
const seeds: Array<Pick<Listing, "id" | "name" | "kind" | "category" | "tagline"> & Partial<Listing>> = [
  { id: "summarize", name: "Summarize a document", kind: "Skill", category: "Productivity", tagline: "Get the main points quickly." },
  { id: "translate", name: "Translate", kind: "Skill", category: "Writing", tagline: "Translate text between languages." },
  { id: "briefing", name: "Daily briefing", kind: "Skill", category: "Productivity", tagline: "Start the day with a short briefing." },
  { id: "notes", name: "Meeting notes", kind: "Skill", category: "Productivity", tagline: "Turn a conversation into notes." },
  { id: "writing", name: "Writing assistant", kind: "Skill", category: "Writing", tagline: "Draft and improve your writing." },
  { id: "review", name: "Code review", kind: "Skill", category: "Developer", tagline: "Find issues in your code." },
  { id: "analysis", name: "Data analysis", kind: "Skill", category: "Data and files", tagline: "Explore and explain your data." },
  { id: "research", name: "Web research", kind: "Tool", category: "Research", tagline: "Find information on the web.", permissions: [read] },
  { id: "calculator", name: "Calculator", kind: "Tool", category: "Data and files", tagline: "Work out numbers and equations." },
  { id: "files", name: "Files and documents", kind: "Tool", category: "Data and files", tagline: "Read and update documents.", permissions: [read, write, remove] },
  { id: "drive", name: "Google Drive", kind: "Connector", category: "Data and files", tagline: "Connect your Drive files.", needs: "oauth:google", configured: false, dataSeenBy: ["Loamz", "OpenAI", "Google"], permissions: [read, write] },
  { id: "spotify", name: "Spotify", kind: "Connector", category: "Media", tagline: "Connect your music.", needs: "oauth:spotify", configured: false, dataSeenBy: ["Loamz", "OpenAI", "Spotify"], permissions: [read, write] },
  { id: "helper", name: "Helper", kind: "Agent", category: "Productivity", tagline: "Help with everyday questions." },
  { id: "organizer", name: "Organizer", kind: "Agent", category: "Calendar and mail", tagline: "Keep plans and tasks organized.", publisher: "Community", trust: "community" },
];
export const catalog: Listing[] = seeds.map((s, i) => ({
  description: s.tagline, icon: s.kind, publisher: "Loamz", trust: "verified", permissions: [], dataSeenBy: ["Loamz", "OpenAI"], version: "1.0", addedAt: `2026-10-${String(27 - i).padStart(2, "0")}`, installs: 1400 - i * 60, trending: (i * 7) % 14, ...s,
}));
export function filterCatalog(items: Listing[], query: Query): Listing[] {
  const text = query.text?.trim().toLocaleLowerCase() ?? "";
  const result = items.filter((item) => (!text || [item.name, item.tagline, item.description, item.category].some((v) => v.toLocaleLowerCase().includes(text))) && (!query.kind || query.kind === "All" || item.kind === query.kind) && (!query.category || query.category === "All" || item.category === query.category));
  return result.sort((a, b) => query.sort === "A to Z" ? a.name.localeCompare(b.name) : query.sort === "Most popular" ? b.installs - a.installs : query.sort === "Trending" ? b.trending - a.trending : query.sort === "Newest" ? b.addedAt.localeCompare(a.addedAt) : catalog.findIndex((x) => x.id === a.id) - catalog.findIndex((x) => x.id === b.id));
}
function validate(item: Listing, permissions: Permissions) {
  if (Object.keys(permissions).length !== item.permissions.length || item.permissions.some((p) => !(["allow", "ask", "block"] as (Choice | undefined)[]).includes(permissions[p.group]))) throw new Error("Choose permissions for each action.");
}
export class FakeMarketplaceApi implements MarketplaceApi {
  private saved = new Map<string, Install>();
  async list(query: Query) { return structuredClone(filterCatalog(catalog, query)); }
  async get(id: string) { return structuredClone(catalog.find((item) => item.id === id)); }
  async installs() { return structuredClone([...this.saved.values()]); }
  async install(id: string, permissions: Permissions) {
    const item = catalog.find((v) => v.id === id);
    if (!item || (item.kind === "Connector" && !item.configured)) throw new Error("This is not available yet.");
    validate(item, permissions); this.saved.set(id, { id, enabled: true, permissions: { ...permissions }, ...(item.kind === "Connector" ? { connection: "connected" as const } : {}) });
  }
  async setEnabled(id: string, on: boolean) { const item = this.saved.get(id); if (!item) throw new Error("This item is not added."); item.enabled = on; }
  async setPermissions(id: string, permissions: Permissions) { const item = this.saved.get(id); const listing = catalog.find((v) => v.id === id); if (!item || !listing) throw new Error("This item is not added."); validate(listing, permissions); item.permissions = { ...permissions }; }
  async remove(id: string) { this.saved.delete(id); }
}
