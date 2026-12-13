import { useState } from "react";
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
  Settings,
  Store,
  Users,
  type LucideIcon,
} from "lucide-react";
import {
  Button,
  Collapsed,
  Dialog,
  DialogContent,
  DialogTrigger,
  SidebarGroup,
  SidebarItem,
  Tooltip,
  cn,
} from "@/src/design";
import { LoamzMark } from "@/src/components/chat/LoamzMark";
import { useAuth } from "@/src/lib/auth";
import { followLink, usePathname } from "@/src/lib/router";
import { ProfileMenu } from "./ProfileMenu";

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
  onToggle: () => void;
  onCreate: () => void;
}

/** The console's main navigation: the product, its places, and at the bottom the person with their workspace. */
export function ConsoleSidebar({ collapsed, narrow, onToggle, onCreate }: SidebarProps) {
  return (
    <Collapsed.Provider value={collapsed}>
      <aside
        className={cn(
          "console-side flex shrink-0 flex-col border-r border-border bg-sidebar transition-[width] duration-150",
          collapsed ? "w-12" : "w-52",
        )}
      >
        <div className={cn("flex h-12 shrink-0 items-center", collapsed ? "justify-center" : "justify-between pl-4 pr-2")}>
          {!collapsed && <Brand />}
          {narrow ? (
            <MobileMenu onCreate={onCreate} />
          ) : (
            <Tooltip label={collapsed ? "Open sidebar" : "Collapse sidebar"} side="right">
              <Button
                variant="ghost"
                size="icon"
                onClick={onToggle}
                aria-expanded={!collapsed}
                aria-label={collapsed ? "Open sidebar" : "Collapse sidebar"}
              >
                <PanelLeft />
              </Button>
            </Tooltip>
          )}
        </div>
        <Navigation />
        <div className="shrink-0 border-t border-border p-2">
          <ProfileMenu onCreate={onCreate} />
        </div>
      </aside>
    </Collapsed.Provider>
  );
}

function Brand() {
  return (
    <span className="flex min-w-0 items-center gap-2 text-sm font-semibold tracking-tight text-foreground">
      <LoamzMark className="icon-free size-5 shrink-0" />
      <span className="truncate">Loamz Agents</span>
    </span>
  );
}

/** On a phone the sidebar stays a strip of icons, and opens as a dialog with the names. */
function MobileMenu({ onCreate }: Pick<SidebarProps, "onCreate">) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Open sidebar">
          <PanelLeft />
        </Button>
      </DialogTrigger>
      <DialogContent title="Loamz Agents" className="max-w-xs p-4">
        <Collapsed.Provider value={false}>
          <Navigation onNavigate={close} />
          <ProfileMenu
            onCreate={() => {
              close();
              onCreate();
            }}
          />
        </Collapsed.Provider>
      </DialogContent>
    </Dialog>
  );
}

function Navigation({ onNavigate }: { onNavigate?: () => void }) {
  const { isWorkspaceAdmin } = useAuth();
  const pathname = usePathname() ?? "/";
  return (
    <nav className="scroll-area flex min-h-0 flex-1 flex-col gap-0.5 px-2 py-1.5" aria-label="Primary">
      {groups.map((group) => (
        <SidebarGroup key={group.label ?? "home"} label={group.label}>
          {group.items
            .filter((item) => !item.adminOnly || isWorkspaceAdmin)
            .map(({ href, label, icon }) => (
              <SidebarItem
                key={href}
                href={href}
                icon={icon}
                active={pathname === href || pathname.startsWith(href + "/")}
                onClick={(event) => {
                  if (followLink(event, href)) onNavigate?.();
                }}
              >
                {label}
              </SidebarItem>
            ))}
        </SidebarGroup>
      ))}
    </nav>
  );
}
