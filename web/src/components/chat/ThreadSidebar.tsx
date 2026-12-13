import { useMemo, useState, useSyncExternalStore } from "react";
import { MoreHorizontal, PanelLeft, Pencil, Search, SquarePen, Trash2, X } from "lucide-react";
import { Button, Menu, MenuContent, MenuItem, MenuTrigger, cn } from "@/src/design";
import type { SessionView } from "@/src/lib/api";

const COLLAPSED = "loamz.chat.threads.collapsed";

function groupByDate(threads: SessionView[]): [string, SessionView[]][] {
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const buckets: [string, number][] = [
    ["Today", today],
    ["Yesterday", today - 86_400_000],
    ["Last 7 days", today - 7 * 86_400_000],
    ["Last 30 days", today - 30 * 86_400_000],
    ["Older", -Infinity],
  ];
  const groups = new Map<string, SessionView[]>(buckets.map(([label]) => [label, []]));
  for (const thread of threads) {
    const label = buckets.find(([, since]) => thread.updated_ms >= since)?.[0] ?? "Older";
    groups.get(label)?.push(thread);
  }
  return [...groups].filter(([, items]) => items.length > 0);
}

function Row({
  icon: Icon,
  label,
  onClick,
  collapsed,
}: {
  icon: typeof SquarePen;
  label: string;
  onClick: () => void;
  collapsed?: boolean;
}) {
  return (
    <Button
      variant="ghost"
      onClick={onClick}
      aria-label={label}
      title={collapsed ? label : undefined}
      className={cn(
        "h-control-lg justify-start gap-3 rounded-lg px-3 text-sm font-medium text-foreground hover:bg-card-hover",
        collapsed ? "w-8 justify-center px-0" : "w-full",
      )}
    >
      <Icon />
      {!collapsed && <span>{label}</span>}
    </Button>
  );
}

/** The chat's own sidebar: a new chat, search, and the conversations by date. */
const COLLAPSED_EVENT = "loamz-chat-sidebar-collapsed";
function subscribeCollapsed(cb: () => void) {
  window.addEventListener("storage", cb);
  window.addEventListener(COLLAPSED_EVENT, cb);
  return () => {
    window.removeEventListener("storage", cb);
    window.removeEventListener(COLLAPSED_EVENT, cb);
  };
}
function readCollapsed(): boolean {
  try {
    return localStorage.getItem(COLLAPSED) === "1";
  } catch {
    return false;
  }
}

export function ThreadSidebar({
  threads,
  failure,
  loading,
  selected,
  onSelect,
  onNew,
  onRename,
  onDelete,
}: {
  threads: SessionView[];
  failure?: React.ReactNode;
  loading: boolean;
  selected: string | null;
  onSelect: (id: string) => void;
  onNew: () => void;
  onRename: (id: string, title: string) => void;
  onDelete: (id: string) => void;
}) {
  const [editing, setEditing] = useState<{ id: string; title: string } | null>(null);
  const [search, setSearch] = useState("");
  const collapsed = useSyncExternalStore(subscribeCollapsed, readCollapsed, () => false);

  const collapse = (value: boolean) => {
    try {
      localStorage.setItem(COLLAPSED, value ? "1" : "0");
    } catch {
      /* not remembered */
    }
    window.dispatchEvent(new Event(COLLAPSED_EVENT));
  };

  const groups = useMemo(() => {
    const query = search.trim().toLowerCase();
    return groupByDate(
      query ? threads.filter((t) => (t.title || "New conversation").toLowerCase().includes(query)) : threads,
    );
  }, [threads, search]);

  const toggle = (
    <Button
      variant="ghost"
      size="icon"
      onClick={() => collapse(!collapsed)}
      aria-label={collapsed ? "Open conversations" : "Collapse conversations"}
    >
      <PanelLeft />
    </Button>
  );

  if (collapsed) {
    return (
      <aside className="console-side flex w-12 shrink-0 flex-col items-center gap-1 border-r border-border bg-card py-2">
        {toggle}
        <Row icon={SquarePen} label="New chat" onClick={onNew} collapsed />
      </aside>
    );
  }

  return (
    <aside className="console-side flex w-60 shrink-0 flex-col overflow-hidden border-r border-border bg-card max-sm:w-48">
      <div className="flex h-12 shrink-0 items-center justify-between px-2">
        <p className="ml-3 text-base font-semibold tracking-tight text-foreground">Chats</p>
        {toggle}
      </div>
      <div className="px-2 pt-2">
        <Row icon={SquarePen} label="New chat" onClick={onNew} />
      </div>
      <div className="px-2 pb-2 pt-2">
        <div className="flex h-control-lg items-center gap-3 rounded-lg border border-border bg-background px-3 text-sm text-muted">
          <Search className="size-4 shrink-0" />
          <input
            aria-label="Search threads"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search threads"
            className="min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-muted"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              aria-label="Clear search"
              className="cursor-pointer rounded-lg p-1 hover:bg-card-hover"
            >
              <X className="size-3" />
            </button>
          )}
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
        <p className="px-1 pb-2 text-2xs font-semibold uppercase tracking-wider text-muted">Recents</p>
        {failure ??
          (groups.length === 0 ? (
            <p className="px-3 py-8 text-center text-xs text-muted">
              {loading ? "Loading…" : search ? "Nothing matches" : "No conversations yet"}
            </p>
          ) : (
            groups.map(([label, items]) => (
              <div key={label} className="pb-3">
                <p className="px-1 pb-1 text-2xs font-semibold uppercase tracking-wider text-muted">{label}</p>
                <ul className="space-y-0.5">
                  {items.map((t) => (
                    <li key={t.id} className="group relative">
                      {editing?.id === t.id ? (
                        <input
                          autoFocus
                          aria-label="Conversation title"
                          value={editing.title}
                          maxLength={200}
                          onChange={(e) => setEditing({ id: t.id, title: e.target.value })}
                          onBlur={() => setEditing(null)}
                          onKeyDown={(e) => {
                            if (e.key === "Escape") setEditing(null);
                            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                              const title = editing.title.trim();
                              setEditing(null);
                              if (title && title !== t.title) onRename(t.id, title);
                            }
                          }}
                          className="h-control-lg w-full rounded-lg border border-border bg-background px-2 text-sm font-medium text-foreground outline-none focus:border-accent"
                        />
                      ) : (
                        <>
                          <button
                            type="button"
                            onClick={() => onSelect(t.id)}
                            aria-current={t.id === selected ? "page" : undefined}
                            title={t.title || "New conversation"}
                            className={cn(
                              "flex h-control-lg w-full cursor-pointer items-center rounded-lg px-2 pr-8 text-left text-sm font-medium transition-colors",
                              t.id === selected
                                ? "bg-accent/20 text-foreground"
                                : "text-foreground hover:bg-card-hover",
                            )}
                          >
                            <span className="truncate">{t.title || "New conversation"}</span>
                          </button>
                          <Menu>
                            <MenuTrigger asChild>
                              <button
                                type="button"
                                aria-label={`Actions for ${t.title || "New conversation"}`}
                                className="absolute right-1 top-1/2 flex size-6 -translate-y-1/2 cursor-pointer items-center justify-center rounded-md text-muted opacity-0 transition-opacity hover:bg-card-hover hover:text-foreground focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100"
                              >
                                <MoreHorizontal className="size-4" />
                              </button>
                            </MenuTrigger>
                            <MenuContent align="end">
                              <MenuItem onSelect={() => setEditing({ id: t.id, title: t.title })}>
                                <Pencil />
                                <span>Rename</span>
                              </MenuItem>
                              <MenuItem tone="danger" onSelect={() => onDelete(t.id)}>
                                <Trash2 />
                                <span>Delete</span>
                              </MenuItem>
                            </MenuContent>
                          </Menu>
                        </>
                      )}
                    </li>
                  ))}
                </ul>
              </div>
            ))
          ))}
      </div>
    </aside>
  );
}
