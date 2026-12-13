import { usePathname } from "@/src/lib/router";
import { useEffect, useState, type ReactNode } from "react";
import { Button, ConfirmHost, Toaster, TooltipProvider, cn } from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { effectiveTheme } from "@/src/lib/theme";
import { LoamzMark } from "./chat/LoamzMark";
import { ConsoleSidebar } from "./shell/ConsoleSidebar";
import { WorkspaceContent } from "./shell/WorkspaceContent";
import { useWorkspaceDialog, WorkspaceDialog } from "./shell/WorkspaceDialog";

export function ConsoleShell({ children }: { children: ReactNode }) {
  const pathname = usePathname() ?? "/";
  const { ready, framed, token } = useAuth();
  const dialog = useWorkspaceDialog();
  const createWorkspace = () => dialog.setNewWsOpen(true);
  const [collapsed, setCollapsed] = useState(false);
  const [narrow, setNarrow] = useState(() => window.matchMedia("(max-width: 640px)").matches);
  useEffect(() => {
    const query = window.matchMedia("(max-width: 640px)");
    const follow = () => setNarrow(query.matches);
    query.addEventListener("change", follow);
    return () => query.removeEventListener("change", follow);
  }, []);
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

  if (!token) return <SignedOut />;
  return (
    <TooltipProvider>
      <div className="console-root flex h-dvh w-full overflow-hidden bg-background text-foreground">
        {/* The host provides navigation when the console is embedded. */}
        {!framed && (
          <ConsoleSidebar
            collapsed={narrow || collapsed}
            narrow={narrow}
            dark={dark}
            onToggle={() => setCollapsed(!collapsed)}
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

/** Shown only when signing in failed or the session ended: otherwise the sign-in page opens by itself. */
function SignedOut() {
  const { error, signIn } = useAuth();
  return (
    <main className="flex h-dvh flex-col items-center justify-center gap-5 bg-background p-6 text-center text-foreground">
      <LoamzMark className="icon-free size-10" />
      <p role="alert" className="text-sm">{error ?? "Your session ended."}</p>
      <Button size="lg" variant="primary" onClick={signIn}>
        Sign in again
      </Button>
    </main>
  );
}
