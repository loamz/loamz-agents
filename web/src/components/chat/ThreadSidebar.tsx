import { useMemo, useState } from "react";
import { MoreHorizontal, PanelLeft, Pencil, Search, SquarePen, Trash2, X } from "lucide-react";
import {
  Button,
  Collapsed,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  SidebarGroup,
  SidebarItem,
  Tooltip,
  cn,
} from "@/src/design";
import type { SessionView } from "@/src/lib/api";
import { useRememberedFlag } from "@/src/lib/rememberedFlag";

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

/** The chat's own sidebar: a new chat, search, and the conversations by date. */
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
  const [collapsed, setCollapsed] = useRememberedFlag("loamz.chat.threads.collapsed");

  const groups = useMemo(() => {
    const query = search.trim().toLowerCase();
    return groupByDate(
      query ? threads.filter((t) => (t.title || "New conversation").toLowerCase().includes(query)) : threads,
    );
  }, [threads, search]);

  const toggleLabel = collapsed ? "Open chats" : "Collapse chats";
  const toggle = (
    <Tooltip label={toggleLabel} side="right">
      <Button
        variant="ghost"
        size="icon"
        onClick={() => setCollapsed(!collapsed)}
        aria-expanded={!collapsed}
        aria-label={toggleLabel}
      >
        <PanelLeft />
      </Button>
    </Tooltip>
  );

  if (collapsed) {
    return (
      <aside className="console-side flex w-12 shrink-0 flex-col border-r border-border bg-background">
        <div className="flex h-12 shrink-0 items-center justify-center">{toggle}</div>
        <div className="px-2 py-1.5">
          <Collapsed.Provider value>
            <SidebarItem icon={SquarePen} onClick={onNew}>
              New chat
            </SidebarItem>
          </Collapsed.Provider>
        </div>
      </aside>
    );
  }

  return (
    <aside className="console-side flex w-60 shrink-0 flex-col overflow-hidden border-r border-border bg-background max-sm:w-48">
      <div className="flex h-12 shrink-0 items-center justify-between pl-4 pr-2">
        <p className="text-sm font-semibold tracking-tight text-foreground">Chats</p>
        {toggle}
      </div>
      <div className="flex shrink-0 flex-col gap-0.5 px-2 pt-1.5">
        <SidebarItem icon={SquarePen} onClick={onNew}>
          New chat
        </SidebarItem>
        <SearchRow value={search} onChange={setSearch} />
      </div>
      <div className="scroll-area flex min-h-0 flex-1 flex-col gap-2 px-2 py-3">
        {failure ??
          (groups.length === 0 ? (
            <p className="px-3 py-8 text-center text-xs text-muted">
              {loading ? "Loading…" : search ? "Nothing matches" : "No conversations yet"}
            </p>
          ) : (
            groups.map(([label, items]) => (
              <SidebarGroup key={label} label={label}>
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
                          className="h-control-md w-full rounded-md border border-border bg-background px-2.5 text-sm text-foreground outline-none focus:border-accent"
                        />
                      ) : (
                        <>
                          <button
                            type="button"
                            onClick={() => onSelect(t.id)}
                            aria-current={t.id === selected ? "page" : undefined}
                            title={t.title || "New conversation"}
                            className={cn(
                              "flex h-control-md w-full cursor-pointer items-center rounded-md px-2.5 pr-8 text-left text-sm transition-colors focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-accent",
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
              </SidebarGroup>
            ))
          ))}
      </div>
    </aside>
  );
}

/** Search, drawn as one more row of the sidebar until it is used. */
function SearchRow({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  return (
    <label className="flex h-control-md cursor-text items-center gap-2.5 rounded-md px-2.5 text-sm transition-colors focus-within:bg-card-hover hover:bg-card-hover">
      <Search className="shrink-0 text-muted" aria-hidden />
      <input
        aria-label="Search chats"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onChange("")}
        placeholder="Search chats"
        className="min-w-0 flex-1 bg-transparent font-medium text-foreground outline-none placeholder:text-foreground"
      />
      {value && (
        <button
          type="button"
          onClick={() => onChange("")}
          aria-label="Clear search"
          className="cursor-pointer rounded p-0.5 text-muted hover:text-foreground"
        >
          <X className="size-3.5" />
        </button>
      )}
    </label>
  );
}
