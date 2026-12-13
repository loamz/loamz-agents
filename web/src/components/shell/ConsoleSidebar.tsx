import { useState } from "react";
import { Link, usePathname } from "@/src/lib/router";
import {
  Activity,
  BookOpen,
  Bot,
  CheckSquare,
  GitBranch,
  GraduationCap,
  MessageSquare,
  PanelLeft,
  Plug,
  Plus,
  Settings,
  Store,
  Users,
  type LucideIcon,
} from "lucide-react";
import {
  Button,
  Dialog,
  DialogContent,
  DialogTrigger,
  Collapsed,
  Select,
  SidebarGroup,
  Tooltip,
  cn,
} from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { SidebarFooter } from "./SidebarFooter";

interface NavDef {
  href: string;
  label: string;
  icon: LucideIcon;
  adminOnly?: boolean;
}

const groups: { label?: string; items: NavDef[] }[] = [
  {
    items: [
      { href: "/chat", label: "Chat", icon: MessageSquare },
      { href: "/marketplace", label: "Marketplace", icon: Store },
    ],
  },
  {
    label: "Build",
    items: [
      { href: "/agents", label: "Agents", icon: Bot },
      { href: "/connections", label: "Connections", icon: Plug },
      { href: "/skills", label: "Skills", icon: GraduationCap },
      { href: "/knowledge", label: "Knowledge", icon: BookOpen },
      { href: "/workflows", label: "Workflows", icon: GitBranch },
    ],
  },
  {
    label: "Observe",
    items: [
      { href: "/runs", label: "Runs", icon: Activity },
      { href: "/approvals", label: "Approvals", icon: CheckSquare },
    ],
  },
  {
    label: "Manage",
    items: [
      { href: "/members", label: "Members", icon: Users, adminOnly: true },
      { href: "/settings", label: "Settings", icon: Settings },
    ],
  },
];

interface SidebarProps {
  collapsed: boolean;
  narrow: boolean;
  dark: boolean;
  onToggle: () => void;
  onCreate: () => void;
}
export function ConsoleSidebar({ collapsed, narrow, dark, onToggle, onCreate }: SidebarProps) {
  return (
    <aside
      className={cn(
        "console-side flex shrink-0 flex-col border-r border-border bg-sidebar transition-[width] duration-150",
        collapsed ? "w-12" : "w-60",
      )}
    >
      <div
        className={cn("flex h-12 shrink-0 items-center px-2", collapsed ? "justify-center" : "justify-between")}
      >
        {!collapsed && (
          <span className="truncate px-1.5 text-sm font-semibold tracking-tight text-foreground">Agents</span>
        )}
        {narrow ? (
          <MobileMenu dark={dark} onCreate={onCreate} />
        ) : (
          <Tooltip label={collapsed ? "Open sidebar" : "Collapse sidebar"} side="right">
            <button
              type="button"
              onClick={onToggle}
              aria-expanded={!collapsed}
              aria-label={collapsed ? "Open sidebar" : "Collapse sidebar"}
              className="flex size-8 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
            >
              <PanelLeft />
            </button>
          </Tooltip>
        )}
      </div>

      {!collapsed && <WorkspaceSwitcher onCreate={onCreate} />}
      <Navigation collapsed={collapsed} />
      <SidebarFooter collapsed={collapsed} dark={dark} />
    </aside>
  );
}

function MobileMenu({ dark, onCreate }: Pick<SidebarProps, "dark" | "onCreate">) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon-sm" aria-label="Open sidebar">
          <PanelLeft />
        </Button>
      </DialogTrigger>
      <DialogContent title="Agents" className="max-w-xs p-4">
        <WorkspaceSwitcher
          onCreate={() => {
            close();
            onCreate();
          }}
        />
        <Navigation collapsed={false} onNavigate={close} />
        <SidebarFooter collapsed={false} dark={dark} />
      </DialogContent>
    </Dialog>
  );
}

function Navigation({ collapsed, onNavigate }: { collapsed: boolean; onNavigate?: () => void }) {
  const { isWorkspaceAdmin } = useAuth();
  const pathname = usePathname() ?? "/";

  return (
    <nav className="flex flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-1.5" aria-label="Primary">
      <Collapsed.Provider value={collapsed}>
        {groups.map((group) => (
          <SidebarGroup key={group.label ?? "home"} label={group.label}>
            {group.items
              .filter((item) => !item.adminOnly || isWorkspaceAdmin)
              .map(({ href, label, icon: Icon }) => {
                const active = pathname === href || pathname.startsWith(href + "/");
                const link = (
                  <Link
                    key={href}
                    href={href}
                    onClick={onNavigate}
                    aria-label={label}
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "flex h-control-md items-center gap-2.5 rounded-md text-sm font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-accent",
                      collapsed ? "justify-center" : "px-2.5",
                      active ? "bg-accent/20 text-foreground" : "text-foreground hover:bg-card-hover",
                    )}
                  >
                    <Icon aria-hidden className={active ? "text-accent" : "text-muted"} />
                    {!collapsed && label}
                  </Link>
                );
                return collapsed ? (
                  <Tooltip key={href} label={label} side="right">
                    {link}
                  </Tooltip>
                ) : (
                  link
                );
              })}
          </SidebarGroup>
        ))}
      </Collapsed.Provider>
    </nav>
  );
}

function WorkspaceSwitcher({ onCreate }: { onCreate: () => void }) {
  const { serverMe, workspaces, workspace, setWorkspace } = useAuth();
  if (!serverMe) return null;
  return (
    <div className="flex items-center gap-1 border-b border-border/60 px-2 pb-2">
      <div className="min-w-0 flex-1">
        {workspaces.length > 0 ? (
          <Select
            value={workspace}
            onValueChange={setWorkspace}
            options={workspaces.map((w) => ({ value: w.id, label: w.name }))}
            aria-label="Workspace"
          />
        ) : (
          <span className="block truncate px-1.5 text-xs text-muted">No workspace</span>
        )}
      </div>
      {serverMe.may_create_workspaces && (
        <Tooltip label="New workspace" side="right">
          <Button
            size="sm"
            variant="ghost"
            onClick={onCreate}
            aria-label="New workspace"
            className="size-8 shrink-0 px-0"
          >
            <Plus />
          </Button>
        </Tooltip>
      )}
    </div>
  );
}
