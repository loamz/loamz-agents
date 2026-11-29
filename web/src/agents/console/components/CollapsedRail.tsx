"use client";

import { ArrowLeft, PanelLeft, Search, SquarePen, Store, type LucideIcon } from "lucide-react";
import { useMemo } from "react";
import { Button, Collapsed, SidebarItem, cn, Tooltip, TooltipProvider } from "../../../design";
import { Avatar } from "../components/groups/Avatar";
import { buildChatItems, isOpenChat } from "../components/chats/items";
import { useConsoleNav } from "../contexts/ConsoleNav";
import { useAuth } from "../contexts/AuthContext";
import type { Agent } from "../lib/api/agents";
import type { Group } from "../lib/api/groups";
import { getVisibleSettingsTabGroups, type SettingsTab } from "./settings/SettingsPanel";

/** A count as a pill on the corner of an icon, "9+" past nine. */
function Count({ n }: { n: number }) {
  return <span className="absolute -right-1.5 -top-1 min-w-4 rounded-full bg-accent px-1 text-center text-2xs font-semibold leading-4 text-accent-foreground ring-2 ring-sidebar">{n > 9 ? "9+" : n}</span>;
}

/** One destination in the rail: the same row the host's sidebar draws, collapsed to its icon (the name is its tooltip). */
function RailButton({ icon, label, onClick, active }: { icon: LucideIcon; label: string; onClick: () => void; active?: boolean }) {
  return (
    <SidebarItem icon={icon} active={active} onClick={onClick}>
      {label}
    </SidebarItem>
  );
}

/** A chat you pinned, as its avatar: a ring when it is the one open, a count for what you have not read, a green dot while it is typing. */
function RailChat({ name, avatar, active, unread, typing, onClick }: { name: string; avatar: string | null; active: boolean; unread: number; typing: boolean; onClick: () => void }) {
  return (
    <Tooltip label={typing ? `${name} is typing…` : name} side="right">
      <Button variant="ghost" onClick={onClick} aria-label={name} aria-current={active ? "page" : undefined} className={cn("relative size-8 h-8! w-8! rounded-full p-0", active && "ring-2 ring-accent")}>
        <Avatar name={name} src={avatar} className="size-7 text-xs" />
        {unread > 0 && !active && <Count n={unread} />}
        {typing && <span className="absolute bottom-0.5 right-0.5 size-2.5 rounded-full bg-success ring-2 ring-sidebar" aria-hidden />}
      </Button>
    </Tooltip>
  );
}

/**
 * The sidebar collapsed to an icon rail, the way ChatGPT does it: the logo on top (it turns into "open sidebar" when you point at it),
 * then new chat, search and the pages, with theme and your account at the bottom. Everything else is in the expanded sidebar.
 */
export function CollapsedRail({
  onExpand,
  onNewChat,
  onSearch,
  onOpenSettings,
  onOpenAgents,
  isAgentsOpen,
  unreadCount,
  agents = [],
  groups = [],
  openGroupId,
  openAgentId = null,
  onOpenAgent,
  onOpenGroup,
  mode = "chat",
  settingsTab,
  onSelectSettingsTab,
  onBackToChat,
}: {
  onExpand: () => void;
  onNewChat: () => void;
  onSearch: () => void;
  onOpenSettings: (tab?: SettingsTab) => void;
  onOpenAgents: () => void;
  isAgentsOpen?: boolean;
  unreadCount?: number;
  /** The chats you pin appear here as avatars. */
  agents?: Agent[];
  groups?: Group[];
  openGroupId?: string | null;
  /** The agent whose conversation is open, to mark its row. */
  openAgentId?: string | null;
  onOpenAgent?: (agent: Agent) => void;
  onOpenGroup?: (groupId: string) => void;
  /** In settings the rail lists the settings pages (as the open sidebar does), not the chat pages. */
  mode?: "chat" | "settings";
  settingsTab?: SettingsTab;
  onSelectSettingsTab?: (tab: SettingsTab) => void;
  onBackToChat?: () => void;
}) {
  const { isAdmin } = useAuth();
  const nav = useConsoleNav();
  const pinnedChats = useMemo(() => buildChatItems(agents, groups).filter((i) => i.pinned), [agents, groups]);

  return (
    <TooltipProvider>
      <div className="console-side console-rail hidden w-12 shrink-0 flex-col border-r border-border bg-sidebar lg:flex">
        <div className="flex h-12 shrink-0 items-center justify-center">
          <Tooltip label="Open sidebar" side="right">
            <button
              type="button"
              onClick={onExpand}
              aria-label="Open sidebar"
              className="flex size-8 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
            >
              <PanelLeft className="size-4" />
            </button>
          </Tooltip>
        </div>

        <Collapsed.Provider value={true}>
        <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-1.5 pt-0.5">
          {mode === "settings" ? (
            <>
              <RailButton icon={ArrowLeft} label="Back to chats" onClick={() => onBackToChat?.()} />
              {getVisibleSettingsTabGroups(isAdmin).map((group, i) => (
                <div key={group.title} className={i === 0 ? "flex flex-col gap-0.5" : "mt-1 flex flex-col gap-0.5 border-t border-border pt-2"}>
                  {group.items.map((item) => (
                    <RailButton key={item.id} icon={item.icon} label={item.label} onClick={() => onSelectSettingsTab?.(item.id)} active={item.id === settingsTab} />
                  ))}
                </div>
              ))}
            </>
          ) : (
            <>
              <RailButton icon={SquarePen} label="New chat" onClick={onNewChat} />
              <RailButton icon={Search} label="Search chats" onClick={onSearch} />
              {nav.openMarketplace && <RailButton icon={Store} label="Marketplace" onClick={nav.openMarketplace} active={nav.marketplaceOpen} />}
              {pinnedChats.length > 0 && (
                <div className="mt-1 flex flex-col items-center gap-1.5 border-t border-border pt-2">
                  {pinnedChats.map((chat) => {
                    const agent = chat.kind === "agent" ? agents.find((a) => a.id === chat.id) : undefined;
                    return (
                      <RailChat
                        key={chat.key}
                        name={chat.name}
                        avatar={chat.avatar}
                        unread={chat.unread}
                        typing={chat.typing.length > 0}
                        active={isOpenChat(chat, { agentId: openAgentId, groupId: openGroupId })}
                        onClick={() => (chat.kind === "group" ? onOpenGroup?.(chat.id) : agent && onOpenAgent?.(agent))}
                      />
                    );
                  })}
                </div>
              )}
            </>
          )}
        </div>
        </Collapsed.Provider>
      </div>
    </TooltipProvider>
  );
}
