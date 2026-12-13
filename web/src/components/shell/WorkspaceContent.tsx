import { usePathname } from "@/src/lib/router";
import { type ReactNode } from "react";
import { Plus } from "lucide-react";
import { Button } from "@/src/design";
import { useAuth } from "@/src/lib/auth";

export function WorkspaceContent({ children, onCreate }: { children: ReactNode; onCreate: () => void }) {
  const { workspaceReady, serverMe, workspace, hostChoosesWorkspace, error } = useAuth();
  const pathname = usePathname() ?? "/";
  // Screens are about one workspace, so they appear only once there is one.
  // The sign-in pages move on by themselves and need none.
  let screen: ReactNode = children;
  if (!pathname.startsWith("/auth") && (!workspaceReady || !serverMe)) {
    screen = <p className="m-auto text-sm text-muted">{error ?? "Loading…"}</p>;
  } else if (!pathname.startsWith("/auth") && !workspace && hostChoosesWorkspace) {
    screen = (
      <div className="m-auto max-w-sm space-y-3 p-6 text-center">
        <h1 className="text-sm font-semibold text-foreground">
          Agents is not connected to this workspace yet
        </h1>
        <p className="text-xs text-muted">
          An admin connects it in the Agents console, under Marketplace, Connectors. You have to be a member
          of the workspace there.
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
            : serverMe?.email
              ? `Ask an admin of a workspace to add ${serverMe.email}.`
              : "Nobody can add you yet, because your email address is not verified. Ask the person who runs this server to verify it."}
        </p>
        {serverMe?.may_create_workspaces && (
          <Button size="sm" onClick={onCreate}>
            <Plus />
            <span>New workspace</span>
          </Button>
        )}
      </div>
    );
  }

  return screen;
}
