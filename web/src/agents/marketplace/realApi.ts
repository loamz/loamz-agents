import { ApiError, authed } from "../../api";
import type { Choice, ConnectorTool, CustomDraft, Install, Kind, Listing, MarketplaceApi, Permissions, Query, Skill, SkillDraft, UploadResult } from "./api";
import { filterCatalog } from "./fakeCatalog";

/** The marketplace of the Loamz Agents server, reached through this site's own address with the signed-in person's token. */
const BASE = "/agents-api/api/v1";

type WireListing = {
  id: string; kind: string; name: string; tagline: string; description: string; icon: string; category: string; publisher: string;
  trust: Listing["trust"]; publisher_url?: string | null; checked_on?: string | null; tools?: Record<string, string>; mcp_url?: string | null;
  permissions: Listing["permissions"]; needs?: string | null; includes?: string[]; provides?: string[]; wants?: string[]; agent_name?: string; role?: string; instructions?: string; data_seen_by: string[]; version: string; added_at: string; installs: number;
};
const kinds: Record<string, Kind> = { skill: "Skill", tool: "Tool", connector: "Connector", agent: "Agent", plugin: "Plugin" };

async function call(path: string, init?: RequestInit): Promise<Response> {
  const r = await authed(`${BASE}${path}`, init);
  if (r.ok) return r;
  let detail = "Try again.";
  try { detail = ((await r.json()) as { detail?: string }).detail ?? detail; } catch { /* keep the default */ }
  throw new ApiError(r.status, "Marketplace", detail);
}
const send = (method: string, path: string, body?: unknown) =>
  call(path, { method, headers: { "content-type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body) });

const listing = (w: WireListing): Listing => ({
  id: w.id, kind: kinds[w.kind] ?? "Tool", name: w.name, tagline: w.tagline, description: w.description, icon: w.icon, category: w.category,
  publisher: w.publisher, trust: w.trust, publisherUrl: w.publisher_url ?? undefined, checkedOn: w.checked_on ?? undefined,
  tools: w.tools ? Object.keys(w.tools) : undefined, permissions: w.permissions, needs: w.needs ?? undefined,
  // A connector can be connected when it points at an MCP server; one that needs a sign-in we cannot offer yet is "coming soon".
  configured: w.kind === "connector" ? !!w.mcp_url && !w.needs : true, mcpUrl: w.mcp_url ?? undefined,
  includes: w.includes?.length ? w.includes : undefined, provides: w.provides?.length ? w.provides : undefined, wants: w.wants?.length ? w.wants : undefined,
  agentName: w.agent_name || undefined, role: w.role || undefined, instructions: w.instructions || undefined, dataSeenBy: w.data_seen_by, version: w.version, addedAt: w.added_at, installs: w.installs, trending: w.installs,
});

const skillOf = (w: { id: string; name: string; description: string; instructions: string; enabled: boolean }): Skill => ({ id: w.id, name: w.name, description: w.description, instructions: w.instructions, enabled: w.enabled });

export class RealMarketplaceApi implements MarketplaceApi {
  skills = {
    list: async (): Promise<Skill[]> => ((await (await call("/me/skills")).json()) as { items: Parameters<typeof skillOf>[0][] }).items.map(skillOf),
    create: async (draft: SkillDraft): Promise<Skill> => skillOf((await (await send("POST", "/me/skills", draft)).json()) as Parameters<typeof skillOf>[0]),
    upload: async (file: File): Promise<UploadResult> => {
      const form = new FormData();
      form.append("file", file);
      const r = await call("/me/skills/upload", { method: "POST", body: form });
      const w = (await r.json()) as { created: Parameters<typeof skillOf>[0][]; findings: UploadResult["findings"] };
      return { created: w.created.map(skillOf), findings: w.findings };
    },
    update: async (id: string, change: Partial<SkillDraft> & { enabled?: boolean }): Promise<Skill> => skillOf((await (await send("PATCH", `/me/skills/${id}`, change)).json()) as Parameters<typeof skillOf>[0]),
    remove: async (id: string): Promise<void> => { await call(`/me/skills/${id}`, { method: "DELETE" }); },
  };
  custom = {
    add: async (draft: CustomDraft): Promise<Listing> => {
      const made = listing((await (await send("POST", "/me/connectors/custom", { name: draft.name, url: draft.url, token: draft.token || null })).json()) as WireListing);
      this.cache = null;
      return made;
    },
  };
  private cache: Listing[] | null = null;
  private async all(): Promise<Listing[]> {
    if (!this.cache) {
      const [catalog, own] = await Promise.all([call("/marketplace"), call("/me/connectors/custom")]);
      this.cache = [...((await catalog.json()) as { items: WireListing[] }).items, ...((await own.json()) as { items: WireListing[] }).items].map(listing);
    }
    return this.cache;
  }
  async list(query: Query) { return filterCatalog(await this.all(), query); }
  async get(id: string) { return (await this.all()).find((i) => i.id === id); }
  async installs(): Promise<Install[]> {
    const [installed, connections] = await Promise.all([call("/me/installs"), call("/me/connections")]);
    const status = new Map(((await connections.json()) as { items: { id: string; status: string }[] }).items.map((c) => [c.id, c.status]));
    return ((await installed.json()) as { items: { id: string; enabled: boolean; permissions: Permissions }[] }).items.map((i) => {
      const s = status.get(i.id);
      return { id: i.id, enabled: i.enabled, permissions: i.permissions, ...(s ? { connection: s === "connected" ? ("connected" as const) : ("attention" as const) } : {}) };
    });
  }
  async install(id: string, permissions: Permissions) { await send("PUT", `/me/installs/${id}`, { permissions: permissions as Record<string, Choice> }); }
  async setEnabled(id: string, on: boolean) { await send("PATCH", `/me/installs/${id}`, { enabled: on }); }
  async setPermissions(id: string, permissions: Permissions) { await send("PATCH", `/me/installs/${id}`, { permissions }); }
  async remove(id: string) {
    const item = await this.get(id);
    if (item?.kind === "Connector") await call(`/me/connections/${id}`, { method: "DELETE" }).catch(() => undefined);
    await call(`/me/installs/${id}`, { method: "DELETE" }).catch(() => undefined);
    this.cache = null; // a connector the person added is gone from the list too
  }
  async connectorTools(id: string): Promise<ConnectorTool[]> {
    const r = (await (await call(`/me/connections/${id}/tools`)).json()) as { items: { name: string; description: string; group: ConnectorTool["group"]; read_hint: boolean }[] };
    return r.items.map((t) => ({ name: t.name, description: t.description, group: t.group, readHint: t.read_hint }));
  }
  async connect(id: string) {
    const r = (await (await send("POST", `/me/connections/${id}/start`)).json()) as { authorization_url?: string };
    return r.authorization_url ?? "";
  }
}
