import { authed } from "../api";
import type { AgentLook } from "./look";

/** One of the person's own agents, or a group of them, as a row in the chat list: it opens that conversation. */
export interface AgentRow {
  /** `agent:<id>` or `agent-group:<id>`, so it never collides with a chat's id. */
  id: string;
  /** Where the agents screen shows it: `/agents/<id>` or `/groups/<id>`. */
  path: string;
  title: string;
  /** What an agent is for (its role). */
  role?: string;
  photo: null;
  /** An agent's own picture (a stored key) and the icon and colour it has without one; groups have neither here. */
  avatar: string | null;
  look: AgentLook | null;
  isGroup: boolean;
  isBotChat: boolean;
  hasAgent: true;
  favorite: false;
  unread: number;
  lastStatus: null;
  last: { text: string; at: number; file?: undefined } | null;
}

interface WireAgent {
  id: string;
  name: string;
  role: string;
  created_at: string;
  last_active: string | null;
  last_message: string | null;
  avatar: string | null;
  look: AgentLook | null;
}

interface WireGroup {
  id: string;
  name: string;
  updated_at: string;
  last_message: string | null;
  avatar: string | null;
  look: AgentLook | null;
  unread: number;
  members: { kind: "human" | "agent"; name: string }[];
}

const API = "/agents-api/api/v1";
const when = (iso: string | null) => (iso ? Date.parse(iso) || 0 : 0);

export const isAgentRow = (c: { id: string }): c is AgentRow => c.id.startsWith("agent:") || c.id.startsWith("agent-group:");

async function list<T>(path: string): Promise<T[]> {
  const res = await authed(`${API}${path}`);
  if (!res.ok) return [];
  const body = (await res.json()) as T[] | { items?: T[] };
  return Array.isArray(body) ? body : (body.items ?? []);
}

/** The person's agents and their groups, as rows. An empty list when the agents service cannot be reached. */
export async function listAgentRows(): Promise<AgentRow[]> {
  try {
    const [agents, groups] = await Promise.all([list<WireAgent>("/agents"), list<WireGroup>("/groups")]);
    return [
      ...agents.map((a): AgentRow => ({
        id: `agent:${a.id}`,
        path: `/agents/${a.id}`,
        title: a.name,
        role: a.role,
        photo: null,
        avatar: a.avatar,
        look: a.look,
        isGroup: false,
        isBotChat: true,
        hasAgent: true,
        favorite: false,
        unread: 0,
        lastStatus: null,
        last: { text: a.last_message || a.role || "Agent", at: when(a.last_active) || when(a.created_at) },
      })),
      // Only groups with an agent in them belong here; the rest are a colleague's direct conversations, which this app does not list.
      ...groups.filter((g) => g.members.some((m) => m.kind === "agent")).map((g): AgentRow => ({
        id: `agent-group:${g.id}`,
        path: `/groups/${g.id}`,
        title: g.name,
        photo: null,
        avatar: g.avatar,
        look: g.look,
        isGroup: true,
        isBotChat: false,
        hasAgent: true,
        favorite: false,
        unread: g.unread,
        lastStatus: null,
        last: { text: g.last_message || g.members.map((m) => m.name).join(", "), at: when(g.updated_at) },
      })),
    ];
  } catch {
    return [];
  }
}

/** A group of the person's own agents (the group is kept by the agents service, as the agents screens always did). Returns its id. */
export async function createAgentGroup(name: string, agentIds: string[]): Promise<string> {
  const res = await authed(`${API}/groups`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ name: name.trim(), kind: "group", members: agentIds.map((id) => ({ member: `agent:${id}`, mode: "mentions" })) }),
  });
  if (!res.ok) throw new Error("Could not make the group");
  return ((await res.json()) as { id: string }).id;
}
