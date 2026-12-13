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
import { Button, Select, SidebarItem, Tooltip, cn } from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { SidebarFooter } from "./SidebarFooter";

interface NavDef {
  href: string;
  label: string;
  icon: LucideIcon;
  match: string;
}

const BASE_NAV: readonly NavDef[] = [
  { href: "/chat", label: "Chat", icon: MessageSquare, match: "/chat" },
  { href: "/marketplace", label: "Marketplace", icon: Store, match: "/marketplace" },
  { href: "/agents", label: "Agents", icon: Bot, match: "/agents" },
  { href: "/skills", label: "Skills", icon: GraduationCap, match: "/skills" },
  { href: "/knowledge", label: "Knowledge", icon: BookOpen, match: "/knowledge" },
  { href: "/connections", label: "Connections", icon: Plug, match: "/connections" },
  { href: "/workflows", label: "Workflows", icon: GitBranch, match: "/workflows" },
  { href: "/approvals", label: "Approvals", icon: CheckSquare, match: "/approvals" },
  { href: "/runs", label: "Runs", icon: Activity, match: "/runs" },
];

interface SidebarProps {
  collapsed: boolean;
  dark: boolean;
  onToggle: () => void;
  onCreate: () => void;
}
export function ConsoleSidebar({ collapsed, dark, onToggle, onCreate }: SidebarProps) {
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
        <Tooltip label={collapsed ? "Open sidebar" : "Collapse sidebar"} side="right">
          <button
            type="button"
            onClick={onToggle}
            aria-label={collapsed ? "Open sidebar" : "Collapse sidebar"}
            className="flex size-8 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
          >
            <PanelLeft />
          </button>
        </Tooltip>
      </div>

      {!collapsed && <WorkspaceSwitcher onCreate={onCreate} />}
      <Navigation collapsed={collapsed} />
      <SidebarFooter collapsed={collapsed} dark={dark} />
    </aside>
  );
}

function Navigation({ collapsed }: { collapsed: boolean }) {
  const { isWorkspaceAdmin } = useAuth();
  const pathname = usePathname() ?? "/";
  const navItems: NavDef[] = [
    ...BASE_NAV,
    ...(isWorkspaceAdmin ? [{ href: "/members", label: "Members", icon: Users, match: "/members" }] : []),
    { href: "/settings", label: "Settings", icon: Settings, match: "/settings" },
  ];

  return (
    <nav className="flex flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-1.5" aria-label="Primary">
      {navItems.map((item) => {
        const Icon = item.icon;
        const active = pathname.startsWith(item.match);

        if (collapsed) {
          return (
            <Tooltip key={item.label} label={item.label} side="right">
              <Link
                href={item.href}
                aria-label={item.label}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "flex h-8 w-8 items-center justify-center rounded-md transition-colors",
                  active
                    ? "bg-card-hover text-foreground font-medium"
                    : "text-muted hover:bg-card-hover hover:text-foreground",
                )}
              >
                <Icon />
              </Link>
            </Tooltip>
          );
        }

        return (
          <Link key={item.label} href={item.href} className="block">
            <SidebarItem icon={Icon} active={active}>
              {item.label}
            </SidebarItem>
          </Link>
        );
      })}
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
