import { Link, usePathname } from "@/src/lib/router";
import { useEffect, useState, type ReactNode } from "react";
import {
  Activity,
  BookOpen,
  Bot,
  CheckSquare,
  Copy,
  GitBranch,
  GraduationCap,
  LogOut,
  MessageSquare,
  Moon,
  PanelLeft,
  Plug,
  Plus,
  Settings,
  Store,
  Sun,
  UserRound,
  Users,
  type LucideIcon,
} from "lucide-react";
import {
  Button,
  ConfirmHost,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Select,
  SidebarItem,
  Toaster,
  Tooltip,
  TooltipProvider,
  cn,
  toast,
} from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { effectiveTheme, setThemePreference } from "@/src/lib/theme";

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

export function ConsoleShell({ children }: { children: ReactNode }) {
  const pathname = usePathname() ?? "/";
  const {
    ready,
    workspaceReady,
    framed,
    token,
    me,
    serverMe,
    workspaces,
    isWorkspaceAdmin,
    error,
    signIn,
    signOut,
    workspace,
    hostChoosesWorkspace,
    setWorkspace,
    refreshWorkspaces,
  } = useAuth();
  const api = useAgentsApi();

  const [collapsed, setCollapsed] = useState(false);
  const [dark, setDark] = useState(false);
  const [newWsOpen, setNewWsOpen] = useState(false);
  const [newWsName, setNewWsName] = useState("");
  const [creatingWs, setCreatingWs] = useState(false);

  useEffect(() => {
    const sync = () => setDark(effectiveTheme() === "dark");
    sync();
    window.addEventListener("chat-theme", sync);
    return () => window.removeEventListener("chat-theme", sync);
  }, []);

  const handleCreateWorkspace = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !newWsName.trim()) return;
    setCreatingWs(true);
    try {
      const res = await api.POST("/api/v1/workspaces", {
        body: { name: newWsName.trim() },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create workspace"));
        return;
      }
      await refreshWorkspaces();
      setWorkspace(res.data.id);
      setNewWsName("");
      setNewWsOpen(false);
      toast.success(`Created workspace ${res.data.name}`);
    } finally {
      setCreatingWs(false);
    }
  };

  if (!ready) {
    return (
      <div className="flex h-dvh items-center justify-center bg-background text-sm text-muted">
        {framed ? "Connecting to workspace…" : "Loading…"}
      </div>
    );
  }

  if (!token) {
    return (
      <div className="flex h-dvh items-center justify-center bg-background p-6">
        <div className="w-full max-w-sm rounded-xl border border-border bg-card p-6 shadow-md">
          <div className="mb-4 flex items-center gap-2.5">
            <div className="flex size-8 items-center justify-center rounded-lg bg-accent text-accent-foreground">
              <Bot />
            </div>
            <div>
              <h1 className="text-base font-semibold text-foreground">Loamz Agents</h1>
            </div>
          </div>
          {error && (
            <p className="mb-4 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
              {error}
            </p>
          )}
          {framed ? (
            <p className="text-xs text-muted">Waiting for workspace token from host…</p>
          ) : (
            <Button className="w-full" onClick={signIn}>
              Sign in with Keycloak
            </Button>
          )}
        </div>
      </div>
    );
  }

  const navItems: NavDef[] = [
    ...BASE_NAV,
    ...(isWorkspaceAdmin
      ? [{ href: "/members", label: "Members", icon: Users, match: "/members" }]
      : []),
    { href: "/settings", label: "Settings", icon: Settings, match: "/settings" },
  ];

  const subject = serverMe?.subject || me?.user || "";
  const displayName = serverMe?.name || me?.name || me?.email || "Account";

  // Framed, the host shows where to go; Chat brings its own sidebar of conversations.
  const hideSidebarInArea = framed;

  // Screens are about one workspace, so they appear only once there is one.
  // The sign-in pages move on by themselves and need none.
  let screen: ReactNode = children;
  if (!pathname.startsWith("/auth") && (!workspaceReady || !serverMe)) {
    screen = <p className="m-auto text-sm text-muted">{error ?? "Loading…"}</p>;
  } else if (!pathname.startsWith("/auth") && !workspace && hostChoosesWorkspace) {
    screen = (
      <div className="m-auto max-w-sm space-y-3 p-6 text-center">
        <h1 className="text-sm font-semibold text-foreground">Agents is not connected to this workspace yet</h1>
        <p className="text-xs text-muted">
          An admin connects it in the Agents console, under Connections. You have to be a member of the workspace there.
        </p>
      </div>
    );
  } else if (!pathname.startsWith("/auth") && !workspace) {
    screen = (
      <div className="m-auto max-w-sm space-y-3 p-6 text-center">
        <h1 className="text-sm font-semibold text-foreground">No workspace yet</h1>
        <p className="text-xs text-muted">
          {serverMe?.may_create_workspaces
            ? "Make your first workspace to start."
            : "Ask an admin of a workspace to add you. They need your subject ID, shown in your account menu."}
        </p>
        {serverMe?.may_create_workspaces && (
          <Button size="sm" onClick={() => setNewWsOpen(true)}>
            <Plus />
            <span>New workspace</span>
          </Button>
        )}
      </div>
    );
  }

  return (
    <TooltipProvider>
      <div className="console-root flex h-dvh w-full overflow-hidden bg-background text-foreground">
        {!hideSidebarInArea && (
          <aside
            className={cn(
              "console-side flex shrink-0 flex-col border-r border-border bg-sidebar transition-[width] duration-150",
              collapsed ? "w-12" : framed ? "console-wrap-open w-[11.5rem]" : "w-60",
            )}
          >
          {/* 48px header */}
          <div className={cn("flex h-12 shrink-0 items-center px-2", collapsed ? "justify-center" : "justify-between")}>
            {!collapsed && (
              <span className="truncate px-1.5 text-sm font-semibold tracking-tight text-foreground">
                Agents
              </span>
            )}
            <Tooltip label={collapsed ? "Open sidebar" : "Collapse sidebar"} side="right">
              <button
                type="button"
                onClick={() => setCollapsed(!collapsed)}
                aria-label={collapsed ? "Open sidebar" : "Collapse sidebar"}
                className="flex size-8 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
              >
                <PanelLeft />
              </button>
            </Tooltip>
          </div>

          {/* Workspace switcher */}
          {!collapsed && serverMe && (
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
                    onClick={() => setNewWsOpen(true)}
                    aria-label="New workspace"
                    className="size-8 shrink-0 px-0"
                  >
                    <Plus />
                  </Button>
                </Tooltip>
              )}
            </div>
          )}

          {/* Nav items: 32px rows */}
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

          {/* Footer */}
          <div className="flex shrink-0 flex-col gap-1 border-t border-border/60 p-2">
            {!framed && (
              <Tooltip label={dark ? "Light theme" : "Dark theme"} side="right">
                <button
                  type="button"
                  onClick={() => setThemePreference(dark ? "light" : "dark")}
                  aria-label="Toggle theme"
                  className={cn(
                    "flex h-8 cursor-pointer items-center gap-2.5 rounded-md px-2 text-sm text-muted transition-colors hover:bg-card-hover hover:text-foreground",
                    collapsed && "w-8 justify-center px-0",
                  )}
                >
                  {dark ? <Sun className="shrink-0" /> : <Moon className="shrink-0" />}
                  {!collapsed && <span className="truncate">{dark ? "Light mode" : "Dark mode"}</span>}
                </button>
              </Tooltip>
            )}
            <Popover>
              <PopoverTrigger asChild>
                <button
                  type="button"
                  aria-label="Account"
                  className={cn(
                    "flex h-8 cursor-pointer items-center gap-2.5 rounded-md px-2 text-sm text-muted transition-colors hover:bg-card-hover hover:text-foreground",
                    collapsed && "w-8 justify-center px-0",
                  )}
                >
                  <UserRound className="shrink-0" />
                  {!collapsed && <span className="truncate">{displayName}</span>}
                </button>
              </PopoverTrigger>
              <PopoverContent side="right" align="end" className="w-64 space-y-3 p-3">
                <div>
                  <div className="text-xs font-semibold text-foreground">{displayName}</div>
                  {me?.email && <div className="text-2xs text-muted">{me.email}</div>}
                </div>
                {subject && (
                  <div className="space-y-1">
                    <div className="text-2xs font-medium text-muted">Your subject ID</div>
                    <div className="flex items-center gap-1.5 rounded border border-border bg-surface px-2 py-1">
                      <code className="flex-1 truncate font-mono text-2xs text-foreground">
                        {subject}
                      </code>
                      <button
                        type="button"
                        aria-label="Copy subject ID"
                        onClick={() => {
                          void navigator.clipboard?.writeText(subject);
                          toast.success("Copied subject ID");
                        }}
                        className="cursor-pointer text-muted hover:text-foreground"
                      >
                        <Copy className="size-3.5" />
                      </button>
                    </div>
                  </div>
                )}
                <Button size="sm" variant="secondary" className="w-full" onClick={signOut}>
                  <LogOut />
                  <span>Sign out</span>
                </Button>
              </PopoverContent>
            </Popover>
          </div>
        </aside>
        )}

        <main
          className={cn(
            "flex min-w-0 flex-1 flex-col overflow-hidden",
            // Chat draws its own card beside its sidebar.
            framed && pathname.startsWith("/chat") ? null : "console-body bg-background",
          )}
        >
          {screen}
        </main>
      </div>

      <Dialog open={newWsOpen} onOpenChange={setNewWsOpen}>
        <DialogContent title="New workspace">
          <form onSubmit={handleCreateWorkspace} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Workspace name</label>
              <Input
                value={newWsName}
                onChange={(e) => setNewWsName(e.target.value)}
                placeholder="e.g. Research"
                required
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setNewWsOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={creatingWs || !newWsName.trim()}>
                {creatingWs ? "Creating…" : "Create"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <ConfirmHost />
      <Toaster />
    </TooltipProvider>
  );
}
