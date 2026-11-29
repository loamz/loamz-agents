"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState, type ReactNode } from "react";
import {
  Bot,
  BookOpen,
  LogOut,
  MessageSquare,
  Moon,
  PanelLeft,
  Plug,
  Sun,
} from "lucide-react";
import {
  Badge,
  Button,
  ConfirmHost,
  SidebarItem,
  Toaster,
  Tooltip,
  TooltipProvider,
  cn,
} from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { effectiveTheme, setThemePreference } from "@/src/lib/theme";

const NAV_ITEMS = [
  { href: "/chat/", label: "Chat", icon: MessageSquare, match: "/chat", soon: false },
  { href: "/agents/", label: "Agents", icon: Bot, match: "/agents", soon: false },
  { href: null, label: "Knowledge", icon: BookOpen, match: "/knowledge", soon: true },
  { href: null, label: "Connections", icon: Plug, match: "/connections", soon: true },
] as const;

export function ConsoleShell({ children }: { children: ReactNode }) {
  const pathname = usePathname() ?? "/";
  const { ready, framed, token, me, error, signIn, signOut, workspace } = useAuth();
  const [collapsed, setCollapsed] = useState(false);
  const [dark, setDark] = useState(false);

  useEffect(() => {
    const sync = () => setDark(effectiveTheme() === "dark");
    sync();
    window.addEventListener("chat-theme", sync);
    return () => window.removeEventListener("chat-theme", sync);
  }, []);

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
              <p className="text-xs text-muted">Workspace: {workspace}</p>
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

  return (
    <TooltipProvider>
      <div className="console-root flex h-dvh w-full overflow-hidden bg-background text-foreground">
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

          {/* Nav items: 32px rows */}
          <nav className="flex flex-1 flex-col gap-1 px-2 py-1" aria-label="Primary">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const active = pathname.startsWith(item.match);

              if (item.soon || !item.href) {
                const row = (
                  <div
                    key={item.label}
                    aria-disabled="true"
                    className={cn(
                      "flex h-8 items-center gap-2.5 rounded-md px-2 text-sm text-muted-foreground opacity-60 select-none",
                      collapsed && "justify-center px-0",
                    )}
                  >
                    <Icon className="shrink-0" />
                    {!collapsed && (
                      <>
                        <span className="flex-1 truncate">{item.label}</span>
                        <Badge className="text-2xs">Soon</Badge>
                      </>
                    )}
                  </div>
                );
                return collapsed ? (
                  <Tooltip key={item.label} label={`${item.label} (Coming soon)`} side="right">
                    {row}
                  </Tooltip>
                ) : (
                  row
                );
              }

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
            <Tooltip label={me?.name || me?.email || "Sign out"} side="right">
              <button
                type="button"
                onClick={signOut}
                aria-label="Sign out"
                className={cn(
                  "flex h-8 cursor-pointer items-center gap-2.5 rounded-md px-2 text-sm text-muted transition-colors hover:bg-card-hover hover:text-foreground",
                  collapsed && "w-8 justify-center px-0",
                )}
              >
                <LogOut className="shrink-0" />
                {!collapsed && (
                  <span className="truncate">{me?.name || me?.email || "Sign out"}</span>
                )}
              </button>
            </Tooltip>
          </div>
        </aside>

        <main className="console-body flex min-w-0 flex-1 flex-col overflow-hidden bg-background">
          {children}
        </main>
      </div>
      <ConfirmHost />
      <Toaster />
    </TooltipProvider>
  );
}
