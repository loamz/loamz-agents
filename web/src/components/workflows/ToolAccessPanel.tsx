import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useState } from "react";
import { Badge, Button, toast } from "@/src/design";
import { formatProblem, type WorkflowToolAccess } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { partsText } from "../agents/parts";

/** Whether the agents of one version of a workflow may use their tools: what it would run, and the admin's yes or no. */
export function ToolAccessPanel({
  workflowId,
  version,
  running,
}: {
  workflowId: string;
  version: number;
  running: boolean;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [access, setAccess] = useState<WorkflowToolAccess | null>(null);
  const [busy, setBusy] = useState(false);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access", {
        params: { path: { ws: workspace, id: workflowId, version } },
      });
      if (isCurrent()) setAccess(requireData(result, "Could not load tool access"));
    },
    [api, workspace, workflowId, version],
  );
  const { error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const decide = async (approve: boolean) => {
    if (!api) return;
    setBusy(true);
    try {
      const path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/tool-access" as const;
      const params = { path: { ws: workspace, id: workflowId, version } };
      const res = approve ? await api.PUT(path, { params }) : await api.DELETE(path, { params });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not change the approval"));
        return;
      }
      toast.success(approve ? `Approved v${version}` : `Revoked v${version}`);
      await load();
    } finally {
      setBusy(false);
    }
  };

  if (loadError) return <LoadError message={loadError} retry={load} />;
  if (!access) return null;
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium text-foreground">
          v{version} · {running ? "what runs now" : "not published yet"}
        </span>
        <Badge tone={access.approved ? "success" : "neutral"}>
          {access.approved ? "Approved" : "Not approved"}
        </Badge>
      </div>
      {access.agents.map((a) => (
        <div
          key={`${a.agent_id}-${a.version}`}
          className="rounded-lg border border-border bg-card p-2.5 text-2xs"
        >
          <div className="font-medium text-foreground">
            {a.name} <span className="font-mono text-muted">v{a.version}</span>
          </div>
          <div className="mt-1 text-muted">Tools: {a.tools.length ? a.tools.join(", ") : "None"}</div>
          <div className="text-muted">Data: {partsText(a.connections) || "None"}</div>
        </div>
      ))}
      <Button
        size="sm"
        variant={access.approved ? "secondary" : "primary"}
        disabled={busy}
        onClick={() => void decide(!access.approved)}
      >
        {access.approved ? "Revoke access" : `Approve v${version}`}
      </Button>
    </div>
  );
}
