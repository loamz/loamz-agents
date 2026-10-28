import { requestJson, requestVoid, requestList } from "./_client";
import type { AgentLook } from "../../../look";

/** Which tools of each connector an agent may use: `{connector: {tool: "allow" | "ask"}}`. A connector with no entry offers every tool; one with an entry offers only those listed. */
export type ToolAccess = Record<string, Record<string, "allow" | "ask">>;

export interface Agent {
  id: string;
  name: string;
  role: string;
  instructions: string;
  /** `null`: every tool. */
  allowed_tools: string[] | null;
  /** Marketplace skills, tools and connectors it uses (listing ids). */
  abilities: string[];
  tool_access: ToolAccess;
  /** Where its files live; the Storage page shows them under its name. */
  workspace_id: string;
  created_at: string;
  /** The agent's one conversation; absent until it is first opened. */
  thread_id: string | null;
  last_active: string | null;
  /** A one-line preview of the last thing said in that conversation. */
  last_message: string | null;
  /** Working on a reply to you right now. */
  working: boolean;
  /** The model it thinks with (`provider/name`), or null for the deployment's own. */
  model: string | null;
  /** Whether that model reads pictures; null while it uses the deployment's. */
  sees: boolean | null;
  /** Its picture (an object key; show it with `buildObjectUrl`), or null for initials. */
  avatar: string | null;
  /** The icon and colour it has when it has no picture, or null for its first letter. */
  look: AgentLook | null;
  /** When you pinned its chat to the top of your list, or null. */
  pinned_at: string | null;
}

export interface AgentInput {
  name: string;
  role: string;
  instructions: string;
  allowed_tools: string[] | null;
  abilities: string[];
  tool_access: ToolAccess;
  model: string | null;
  look: AgentLook | null;
}

/** What the model drafted from a person's description: the form to start from, and what it could not give. */
export interface AgentDraft {
  name: string;
  role: string;
  instructions: string;
  abilities: string[];
  missing: string[];
}

export interface ToolInfo {
  name: string;
  description: string;
}

export const agentsApi = {
  async getAgents(): Promise<Agent[]> {
    return requestList<Agent>("/agents");
  },

  async getAgentTools(): Promise<ToolInfo[]> {
    return requestList<ToolInfo>("/agents/tools");
  },

  /** A draft agent for a sentence of description. Nothing is created. */
  async draftAgent(prompt: string): Promise<AgentDraft> {
    return requestJson<AgentDraft>("/agents/draft", { method: "POST", body: JSON.stringify({ prompt }) });
  },

  async createAgent(body: AgentInput): Promise<Agent> {
    return requestJson<Agent>("/agents", { method: "POST", body: JSON.stringify(body) });
  },

  async updateAgent(id: string, body: AgentInput): Promise<Agent> {
    const { allowed_tools, model, look, ...rest } = body;
    // `null` means "all tools" and "the deployment's model": for a patch, where null also means "leave it", they are flags.
    return requestJson<Agent>(`/agents/${id}`, {
      method: "PATCH",
      body: JSON.stringify({
        ...rest,
        ...(allowed_tools === null ? { all_tools: true } : { allowed_tools }),
        ...(model === null ? { default_model: true } : { model }),
        ...(look === null ? { clear_look: true } : { look }),
      }),
    });
  },

  /** The agent's conversation (made the first time), to talk to it directly. */
  async openAgentThread(id: string): Promise<string> {
    return (await requestJson<{ id: string }>(`/agents/${id}/thread`, { method: "POST" })).id;
  },

  async setAgentPhoto(id: string, file: File): Promise<Agent> {
    const form = new FormData();
    form.append("file", file);
    return requestJson<Agent>(`/agents/${id}/avatar`, { method: "PUT", body: form });
  },

  async clearAgentAvatar(id: string): Promise<Agent> {
    return requestJson<Agent>(`/agents/${id}/avatar`, { method: "DELETE" });
  },

  async setAgentPinned(id: string, pinned: boolean): Promise<Agent> {
    return requestJson<Agent>(`/agents/${id}/pin`, { method: pinned ? "PUT" : "DELETE" });
  },

  async deleteAgent(id: string): Promise<void> {
    await requestVoid(`/agents/${id}`, { method: "DELETE" });
  },
};
