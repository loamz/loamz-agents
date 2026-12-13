import { Copy, LogOut, Moon, Sun, UserRound } from "lucide-react";
import { Button, Popover, PopoverContent, PopoverTrigger, Tooltip, cn, toast } from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { setThemePreference } from "@/src/lib/theme";

export function SidebarFooter({ collapsed, dark }: { collapsed: boolean; dark: boolean }) {
  const { serverMe, me, signOut } = useAuth();
  const subject = serverMe?.subject || me?.user || "";
  const displayName = serverMe?.name || me?.name || me?.email || "Account";
  return (
    <div className="flex shrink-0 flex-col gap-1 border-t border-border/60 p-2">
      <ThemeToggle collapsed={collapsed} dark={dark} />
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
                <code className="flex-1 truncate font-mono text-2xs text-foreground">{subject}</code>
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
  );
}

function ThemeToggle({ collapsed, dark }: { collapsed: boolean; dark: boolean }) {
  return (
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
  );
}
