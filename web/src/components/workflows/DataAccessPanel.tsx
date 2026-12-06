"use client";

import { useCallback, useEffect, useState } from "react";
import { Badge, Button, toast } from "@/src/design";
import { formatProblem, type DataAccessView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

/** Whether one version of a workflow may read data: what it would run, and the admin's yes or no. */
export function DataAccessPanel({ workflowId, version, running }: { workflowId: string; version: number; running: boolean }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [access, setAccess] = useState<DataAccessView | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", {
      params: { path: { ws: workspace, id: workflowId, version } },
    });
    setAccess(res.data ?? null);
  }, [api, workspace, workflowId, version]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", {
        params: { path: { ws: workspace, id: workflowId, version } },
      });
      if (!cancelled) setAccess(res.data ?? null);
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, workflowId, version]);

  const decide = async (approve: boolean) => {
    if (!api) return;
    setBusy(true);
    try {
      const path = "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access" as const;
      const params = { path: { ws: workspace, id: workflowId, version } };
      const res = approve ? await api.PUT(path, { params }) : await api.DELETE(path, { params });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not update workflow data access"));
        return;
      }
      toast.success(approve ? `Approved v${version}` : `Revoked v${version}`);
      await load();
    } finally {
      setBusy(false);
    }
  };

  if (!access) return null;
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium text-foreground">
          v{version} · {running ? "what runs now" : "not published yet"}
        </span>
        <Badge tone={access.approved ? "success" : "neutral"}>{access.approved ? "Approved" : "Not approved"}</Badge>
      </div>
      {access.agents.map((a) => (
        <div key={`${a.agent_id}-${a.version}`} className="rounded-lg border border-border bg-card p-2.5 text-2xs">
          <div className="font-medium text-foreground">
            {a.name} <span className="font-mono text-muted">v{a.version}</span>
          </div>
          <div className="mt-1 text-muted">Tools: {a.tools.length ? a.tools.join(", ") : "None"}</div>
          <div className="text-muted">Catalogs: {a.catalogs.length ? a.catalogs.join(", ") : "None"}</div>
        </div>
      ))}
      <Button size="sm" variant={access.approved ? "secondary" : "primary"} disabled={busy} onClick={() => void decide(!access.approved)}>
        {access.approved ? "Revoke access" : `Approve v${version}`}
      </Button>
    </div>
  );
}
