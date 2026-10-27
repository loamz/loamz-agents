import { authed } from "../api";

/** One of the person's own agents (the ones they made) as a row in the chat list: it opens that agent's conversation. */
export interface AgentRow {
  /** `agent:<agent id>`, so it never collides with a chat's id. */
  id: string;
  agentId: string;
  title: string;
  photo: null;
  isGroup: false;
  isBotChat: true;
  hasAgent: true;
  favorite: false;
  unread: 0;
  lastStatus: null;
  last: { text: string; at: number; file?: undefined } | null;
}

interface Wire {
  id: string;
  name: string;
  role: string;
  created_at: string;
  last_active: string | null;
  last_message: string | null;
}

const API = "/agents-api/api/v1";
const when = (iso: string | null) => (iso ? Date.parse(iso) || 0 : 0);

export const isAgentRow = (c: { id: string }): c is AgentRow => c.id.startsWith("agent:");

/** The person's agents, newest activity first. An empty list when the agents service cannot be reached. */
export async function listAgentRows(): Promise<AgentRow[]> {
  try {
    const res = await authed(`${API}/agents`);
    if (!res.ok) return [];
    const body = (await res.json()) as Wire[] | { items?: Wire[] };
    const items = Array.isArray(body) ? body : (body.items ?? []);
    return items.map((a) => ({
      id: `agent:${a.id}`,
      agentId: a.id,
      title: a.name,
      photo: null,
      isGroup: false,
      isBotChat: true,
      hasAgent: true,
      favorite: false,
      unread: 0,
      lastStatus: null,
      last: { text: a.last_message || a.role || "Agent", at: when(a.last_active) || when(a.created_at) },
    }));
  } catch {
    return [];
  }
}

/** The agent's one conversation (made the first time it is opened): the id the agents screen opens at `/chat/<id>`. */
export async function openAgentThread(agentId: string): Promise<string> {
  const res = await authed(`${API}/agents/${agentId}/thread`, { method: "POST" });
  if (!res.ok) throw new Error("Could not open the agent");
  return ((await res.json()) as { id: string }).id;
}
