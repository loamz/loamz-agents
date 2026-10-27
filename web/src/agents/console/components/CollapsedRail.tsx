"use client";

import { ArrowLeft, Bell, Bot, CalendarClock, MessagesSquare, LogOut, Plus, Search, Store, User, type LucideIcon } from "lucide-react";
import { useMemo, useState } from "react";
import { Button, cn, Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger, Text, Tooltip, TooltipProvider, confirmAction } from "../../../design";
import { SidebarToggleIcon } from "../components/SidebarToggleIcon";
import { Avatar } from "../components/groups/Avatar";
import { buildChatItems, isOpenChat } from "../components/chats/items";
import { useConsoleNav } from "../contexts/ConsoleNav";
import { useAuth } from "../contexts/AuthContext";
import type { Agent } from "../lib/api/agents";
import type { Group } from "../lib/api/groups";
import { getVisibleSettingsTabGroups, type SettingsTab } from "./settings/SettingsPanel";

/** Every item in the rail sits on the same 44px square, so icons, meters and the avatar share one grid and one hover. */
const SLOT = "relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors";
/** The same slot for the interactive ones: a design `Button`, restyled to the rail's square so focus, disabled and press behave like every button. */
const BUTTON = "size-11 h-11! w-11! rounded-xl p-0 text-muted";

/** A count as a pill on the corner of an icon, "9+" past nine. */
function Count({ n }: { n: number }) {
  return <span className="absolute -right-1.5 -top-1 min-w-4 rounded-full bg-accent px-1 text-center text-2xs font-semibold leading-4 text-accent-foreground ring-2 ring-card">{n > 9 ? "9+" : n}</span>;
}

/**
 * One destination in the rail: its icon with its name under it, a tinted pill when its page is open, and a count when something is waiting.
 * `compact` drops the name (the settings pages, whose names are long) and keeps it as a tooltip.
 */
function RailButton({ icon: Icon, label, onClick, active, count, compact, highlight }: { icon: LucideIcon; label: string; onClick: () => void; active?: boolean; count?: number; compact?: boolean; highlight?: boolean }) {
  return (
    <Tooltip label={label} side="right">
      <Button
        variant="ghost"
        onClick={onClick}
        aria-label={label}
        aria-current={active ? "page" : undefined}
        className={cn("relative h-auto! w-full flex-col gap-1 rounded-xl px-1 py-2 text-muted", compact && "size-11 h-11! w-11 py-0", active ? "bg-accent/20 text-accent hover:bg-accent/20" : highlight ? "text-accent-2 hover:bg-accent-2/12" : "hover:text-foreground")}
      >
        <span className="relative">
          <Icon aria-hidden />
          {count !== undefined && count > 0 && <Count n={count} />}
        </span>
        {!compact && <span className="w-full truncate text-center text-2xs font-medium leading-none">{label}</span>}
      </Button>
    </Tooltip>
  );
}

/** A chat you pinned, as its avatar: a ring when it is the one open, a count for what you have not read, a green dot while it is typing. */
function RailChat({ name, avatar, active, unread, typing, onClick }: { name: string; avatar: string | null; active: boolean; unread: number; typing: boolean; onClick: () => void }) {
  return (
    <Tooltip label={typing ? `${name} is typing…` : name} side="right">
      <Button variant="ghost" onClick={onClick} aria-label={name} aria-current={active ? "page" : undefined} className={cn("relative size-11 h-11! rounded-full p-0", active && "ring-2 ring-accent")}>
        <Avatar name={name} src={avatar} className="size-9 text-sm" />
        {unread > 0 && !active && <Count n={unread} />}
        {typing && <span className="absolute bottom-0.5 right-0.5 size-2.5 rounded-full bg-success ring-2 ring-card" aria-hidden />}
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
  onOpenScheduled,
  onOpenAgents,
  onOpenNotifications,
  isAgentsOpen,
  isScheduledOpen,
  isNotificationsOpen,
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
  onOpenScheduled: () => void;
  onOpenAgents: () => void;
  isAgentsOpen?: boolean;
  onOpenNotifications: () => void;
  isScheduledOpen?: boolean;
  isNotificationsOpen?: boolean;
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
  const { user, isAuthenticated, isAdmin, login, logout } = useAuth();
  const nav = useConsoleNav();
  const [hoverLogo, setHoverLogo] = useState(false);
  const pinnedChats = useMemo(() => buildChatItems(agents, groups).filter((i) => i.pinned), [agents, groups]);
  const chatUnread = groups.reduce((n, g) => n + g.unread, 0);

  const name = isAuthenticated && user ? (user.name ?? user.email ?? "My Account") : "My Account";

  return (
    <TooltipProvider>
      <div className="console-side hidden w-14 shrink-0 flex-col items-center gap-1 border-r border-border bg-card px-1.5 py-3 lg:flex">
        <Tooltip label="Open sidebar" side="right">
          <Button
            variant="ghost"
            size="icon"
            onClick={onExpand}
            onMouseEnter={() => setHoverLogo(true)}
            onMouseLeave={() => setHoverLogo(false)}
            onFocus={() => setHoverLogo(true)}
            onBlur={() => setHoverLogo(false)}
            aria-label="Open sidebar"
            className={BUTTON}
          >
            <SidebarToggleIcon direction="open" />
          </Button>
        </Tooltip>

        <div className="mt-3 flex w-full flex-col items-center gap-1">
          {mode === "settings" ? (
            <>
              <RailButton compact icon={ArrowLeft} label="Back to chats" onClick={() => onBackToChat?.()} />
              {getVisibleSettingsTabGroups(isAdmin).map((group, i) => (
                <div key={group.title} className={i === 0 ? "flex flex-col items-center gap-1" : "mt-1 flex flex-col items-center gap-1 border-t border-border pt-2"}>
                  {group.items.map((item) => (
                    <RailButton compact key={item.id} icon={item.icon} label={item.label} onClick={() => onSelectSettingsTab?.(item.id)} active={item.id === settingsTab} />
                  ))}
                </div>
              ))}
            </>
          ) : (
            <>
              <RailButton compact highlight icon={Plus} label="New chat" onClick={onNewChat} />
              <RailButton compact icon={Search} label="Search chats" onClick={onSearch} />
              <RailButton compact icon={CalendarClock} label="Scheduled tasks" onClick={onOpenScheduled} active={isScheduledOpen} />
              <RailButton compact icon={Bell} label="Notifications" onClick={onOpenNotifications} active={isNotificationsOpen} count={unreadCount} />
              {nav.openMarketplace && <RailButton compact icon={Store} label="Marketplace" onClick={nav.openMarketplace} active={nav.marketplaceOpen} />}
              {pinnedChats.length > 0 && (
                <div className="mt-1 flex flex-col items-center gap-1.5 border-t border-border pt-2.5">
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

      </div>
    </TooltipProvider>
  );
}
