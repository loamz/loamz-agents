"use client";

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Bot } from "lucide-react";
import { cn, confirmAction, toast } from "../../../../design";
import { api } from "../../lib/api";
import type { Agent, ToolInfo } from "../../lib/api/agents";
import type { Group } from "../../lib/api/groups";
import { chatKey, MAX_PINS, setPinned, type ChatKind } from "../../lib/pins";
import { reportError } from "../../lib/report-error";
import { GroupChat } from "../../components/groups/GroupChat";
import { NewGroup } from "../../components/groups/NewGroup";
import { AgentDetail } from "./AgentDetail";
import { NewAgent } from "./NewAgent";

export const NEW = "new";
/** What the address names: an agent (its conversation, or its profile with `tab: "info"`) or a group. */
export type ChatSelection = { kind: ChatKind; id: string | null; tab?: "info" | null } | null;

type Props = {
  agents: Agent[];
  groups: Group[];
  /** What the address says is open: an agent or a group, `new` for the form, or nothing. */
  selection: ChatSelection;
  onSelect: (kind: ChatKind, id: string | null, tab?: "info") => void;
  /** Open an agent's account, read only. */
  onViewAs: (agentId: string) => void;
  /** Agents or groups changed (made, edited, deleted, read): lists elsewhere should refresh. */
  onChanged: () => void;
  /** The open agent's conversation, drawn by the page (it owns the streaming state), shown where its profile would be. */
  conversation: ReactNode;
  /** Whether the chats list is collapsed on desktop. */
  listCollapsed?: boolean;
  onToggleList?: () => void;
};

/**
 * The messenger: every agent and group as a chat list on the left, and whatever you opened on the right: a group's conversation, or an agent as a contact.
 * On a phone it is one or the other. Pinned chats are the ones the sidebar keeps; the rest are found here.
 */
export function ChatsPanel({ agents, groups, selection, onSelect, onViewAs, onChanged, conversation, listCollapsed: externalCollapsed, onToggleList }: Props) {
  const [internalCollapsed, setInternalCollapsed] = useState(false);
  const isCollapsed = externalCollapsed !== undefined ? externalCollapsed : internalCollapsed;
  const toggleList = onToggleList || (() => setInternalCollapsed((c) => !c));
  const [tools, setTools] = useState<ToolInfo[]>([]);
  useEffect(() => {
    api.getAgentTools().then(setTools).catch((err) => reportError("Couldn't load the tool list", err));
  }, []);

  const agent = selection?.kind === "agent" && selection.id ? (agents.find((a) => a.id === selection.id) ?? null) : null;
  const group = selection?.kind === "group" && selection.id ? (groups.find((g) => g.id === selection.id) ?? null) : null;

  const removeAgent = async (a: Agent) => {
    if (!(await confirmAction({ title: `Delete ${a.name}?`, description: "Its files are deleted too. Conversations you had with it stay, as ordinary ones.", confirmLabel: "Delete", danger: true }))) return;
    try {
      await api.deleteAgent(a.id);
      onChanged();
      onSelect("agent", null);
    } catch (err) {
      reportError("Couldn't delete the agent", err);
    }
  };

  /** The agent's contact card beside its conversation. */
  const profile = (agent: Agent) => (
    <AgentDetail
      key={agent.id}
      agent={agent}
      others={agents.filter((a) => a.id !== agent.id)}
      groups={[]}
      onChat={() => onSelect("agent", agent.id)}
      onOpenGroup={(id) => onSelect("group", id)}
      tools={tools}
      onBack={() => onSelect("agent", null)}
      onSaved={(saved) => {
        onChanged();
        onSelect("agent", saved.id, "info");
      }}
      onPictureChanged={onChanged}
      onDelete={() => void removeAgent(agent)}
    />
  );

  return (
    <div className="@container h-full w-full bg-background text-foreground">
      <div className="flex h-full min-h-0 w-full overflow-hidden">
        <div className="min-h-0 flex-1 min-w-0 flex flex-col">
          {selection?.kind === "group" && selection.id === NEW ? (
            <NewGroup
              agents={agents}
              onBack={() => onSelect("group", null)}
              onCreated={(g) => {
                onChanged();
                onSelect("group", g.id);
              }}
            />
          ) : group ? (
            <GroupChat
              key={group.id}
              group={group}
              agents={agents}
              onBack={() => onSelect("group", null)}
              onToggleList={toggleList}
              isListOpen={!isCollapsed}
              onChanged={onChanged}
              onDeleted={() => {
                onChanged();
                onSelect("group", null);
              }}
            />
          ) : agent && selection?.tab === "info" ? (
            <div className="h-full min-h-0 w-full">{profile(agent)}</div>
          ) : agent ? (
            <div className="relative flex h-full min-h-0 w-full min-w-0 flex-col">{conversation}</div>
          ) : selection?.kind === "agent" && selection.id === NEW ? (
            <NewAgent
              tools={tools}
              onBack={() => onSelect("agent", null)}
              // Made: straight into its conversation, where it is used.
              onCreated={(saved) => {
                onChanged();
                onSelect("agent", saved.id);
              }}
            />
          ) : (
            <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
              <div className="flex size-16 items-center justify-center rounded-2xl bg-badge text-muted">
                <Bot className="icon-free size-8" aria-hidden />
              </div>
              <p className="text-base font-semibold text-foreground">Your agents</p>
              <p className="max-w-sm text-sm text-muted">Pick an agent to see or change its role, instructions and tools, or to chat with it. New agents start with the + button.</p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
