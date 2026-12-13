import { usePathname } from "@/src/lib/router";
import { useEffect, useState, type ReactNode } from "react";
import { Bot } from "lucide-react";
import { Button, ConfirmHost, Toaster, TooltipProvider, cn } from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { effectiveTheme } from "@/src/lib/theme";
import { ConsoleSidebar } from "./shell/ConsoleSidebar";
import { WorkspaceContent } from "./shell/WorkspaceContent";
import { useWorkspaceDialog, WorkspaceDialog } from "./shell/WorkspaceDialog";

export function ConsoleShell({ children }: { children: ReactNode }) {
  const pathname = usePathname() ?? "/";
  const { ready, framed, token } = useAuth();
  const dialog = useWorkspaceDialog();
  const createWorkspace = () => dialog.setNewWsOpen(true);
  const [collapsed, setCollapsed] = useState<boolean>();
  const [narrow, setNarrow] = useState(() => window.matchMedia("(max-width: 640px)").matches);
  useEffect(() => {
    const query = window.matchMedia("(max-width: 640px)");
    const follow = () => setNarrow(query.matches);
    query.addEventListener("change", follow);
    return () => query.removeEventListener("change", follow);
  }, []);
  const compact = collapsed ?? (narrow && pathname.startsWith("/agents"));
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

  if (!token) return <SignIn />;
  return (
    <TooltipProvider>
      <div className="console-root flex h-dvh w-full overflow-hidden bg-background text-foreground">
        {/* The host provides navigation when the console is embedded. */}
        {!framed && (
          <ConsoleSidebar
            collapsed={compact}
            dark={dark}
            onToggle={() => setCollapsed(!compact)}
            onCreate={createWorkspace}
          />
        )}

        <main
          className={cn(
            "flex min-w-0 flex-1 flex-col overflow-hidden",
            // Chat draws its own card beside its sidebar.
            framed && pathname.startsWith("/chat") ? null : "console-body bg-background",
          )}
        >
          <WorkspaceContent onCreate={createWorkspace}>{children}</WorkspaceContent>
        </main>
      </div>

      <WorkspaceDialog dialog={dialog} />

      <ConfirmHost />
      <Toaster />
    </TooltipProvider>
  );
}

function SignIn() {
  const { framed, error, signIn } = useAuth();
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
