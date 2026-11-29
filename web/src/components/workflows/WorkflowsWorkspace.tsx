"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { ArrowLeft, GitBranch, Globe, Play, Plus, ShieldCheck, Trash2, Zap } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Textarea,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import {
  formatProblem,
  formatTime,
  type DataAccessView,
  type WorkflowDefinition,
  type WorkflowDetail,
  type WorkflowView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { WorkflowEditor } from "./WorkflowEditor";

function WorkflowDetailView({ workflowId }: { workflowId: string }) {
  const router = useRouter();
  const { workspace, serverMe, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const [detail, setDetail] = useState<WorkflowDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  const [topicsInput, setTopicsInput] = useState("");
  const [savingTriggers, setSavingTriggers] = useState(false);

  const [dataAccess, setDataAccess] = useState<DataAccessView | null>(null);
  const [accessBusy, setAccessBusy] = useState(false);

  const [runOpen, setRunOpen] = useState(false);
  const [runInputJson, setRunInputJson] = useState('{\n  "task": ""\n}');
  const [startingRun, setStartingRun] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const [wRes, tRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/workflows/{id}", {
          params: { path: { ws: workspace, id: workflowId } },
        }),
        api.GET("/api/v1/workspaces/{ws}/workflows/{id}/triggers", {
          params: { path: { ws: workspace, id: workflowId } },
        }),
      ]);
      if (wRes.error || !wRes.data) {
        toast.error(formatProblem(wRes.error, "Could not load workflow"));
        setDetail(null);
        return;
      }
      setDetail(wRes.data);
      if (tRes.data) {
        setTopicsInput(tRes.data.topics.join(", "));
      }

      if (!standalone && isWorkspaceAdmin && wRes.data.latest_version > 0) {
        const daRes = await api.GET(
          "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access",
          {
            params: {
              path: {
                ws: workspace,
                id: workflowId,
                version: wRes.data.latest_version,
              },
            },
          },
        );
        if (daRes.data) setDataAccess(daRes.data);
      }
    } finally {
      setLoading(false);
    }
  }, [api, workspace, workflowId, standalone, isWorkspaceAdmin]);

  useEffect(() => {
    void load();
  }, [load]);

  const handleSaveVersion = async (definition: WorkflowDefinition) => {
    if (!api || !detail) return;
    setSaving(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/workflows/{id}", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { definition },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save workflow version"));
        return;
      }
      toast.success(`Saved version v${res.data?.version ?? ""}`);
      await load();
    } finally {
      setSaving(false);
    }
  };

  const handlePublish = async (version: number) => {
    if (!api || !detail) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/workflows/{id}/publish", {
      params: { path: { ws: workspace, id: detail.id } },
      body: { version },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not update publish state"));
      return;
    }
    toast.success(version === 0 ? "Taken back from workspace" : `Published v${version}`);
    await load();
  };

  const handleSaveTriggers = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !detail) return;
    setSavingTriggers(true);
    try {
      const topics = topicsInput
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const res = await api.PUT("/api/v1/workspaces/{ws}/workflows/{id}/triggers", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { topics },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save triggers"));
        return;
      }
      toast.success("Triggers saved");
    } finally {
      setSavingTriggers(false);
    }
  };

  const handleDataAccess = async (approve: boolean) => {
    if (!api || !detail) return;
    setAccessBusy(true);
    try {
      const params = {
        path: { ws: workspace, id: detail.id, version: detail.latest_version },
      };
      const res = approve
        ? await api.PUT("/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access", {
            params,
          })
        : await api.DELETE(
            "/api/v1/workspaces/{ws}/workflows/{id}/versions/{version}/data-access",
            { params },
          );
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not update workflow data access"));
        return;
      }
      toast.success(approve ? "Workflow data access approved" : "Workflow data access revoked");
      await load();
    } finally {
      setAccessBusy(false);
    }
  };

  const handleStartRun = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !detail) return;
    let parsedInput: unknown = {};
    try {
      parsedInput = runInputJson.trim() ? JSON.parse(runInputJson) : {};
    } catch {
      toast.error("Input must be valid JSON");
      return;
    }
    setStartingRun(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflows/{id}/runs", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { input: parsedInput },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not start run"));
        return;
      }
      setRunOpen(false);
      router.push(`/workflows/run?id=${encodeURIComponent(res.data.id)}`);
    } finally {
      setStartingRun(false);
    }
  };

  const handleDelete = async () => {
    if (!api || !detail) return;
    const ok = await confirmAction({
      title: `Delete ${detail.name}?`,
      description: "This permanently deletes the workflow and its versions.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/workflows/{id}", {
      params: { path: { ws: workspace, id: detail.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete workflow"));
      return;
    }
    toast.success("Workflow deleted");
    router.replace("/workflows");
  };

  if (loading && !detail) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted">
        Loading workflow…
      </div>
    );
  }

  if (!detail) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-6">
        <p className="text-sm text-muted">Workflow not found.</p>
        <Link href="/workflows">
          <Button variant="secondary">Back to Workflows</Button>
        </Link>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex min-w-0 items-center gap-2.5">
          <Link
            href="/workflows"
            aria-label="Back to Workflows"
            className="flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
          >
            <ArrowLeft />
          </Link>
          <h1 className="truncate text-sm font-semibold text-foreground">{detail.name}</h1>
          {detail.published_version > 0 ? (
            <Badge tone="success">Published v{detail.published_version}</Badge>
          ) : (
            <Badge>Draft</Badge>
          )}
        </div>
        <div className="flex items-center gap-2">
          {detail.published_version > 0 && (
            <Button size="sm" onClick={() => setRunOpen(true)}>
              <Play />
              <span>Start run</span>
            </Button>
          )}
          {detail.mine && (
            <>
              {detail.published_version > 0 ? (
                <Button size="sm" variant="secondary" onClick={() => void handlePublish(0)}>
                  Unpublish
                </Button>
              ) : (
                <Button size="sm" variant="secondary" onClick={() => void handlePublish(detail.latest_version)}>
                  <Globe />
                  <span>Publish v{detail.latest_version}</span>
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={() => void handleDelete()} aria-label="Delete workflow">
                <Trash2 className="text-danger" />
              </Button>
            </>
          )}
        </div>
      </header>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex-1 overflow-y-auto p-6">
          <div className="mx-auto max-w-2xl">
            <WorkflowEditor
              name={detail.name}
              nameEditable={false}
              initial={detail.definition ?? { steps: [] }}
              submitLabel="Save new version"
              submitting={saving}
              onSubmit={handleSaveVersion}
            />
          </div>
        </div>

        <aside className="w-80 shrink-0 space-y-6 overflow-y-auto border-l border-border bg-surface p-4">
          {/* Triggers */}
          <form onSubmit={handleSaveTriggers} className="space-y-2.5">
            <div className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted">
              <Zap className="size-3.5" />
              <span>Triggers</span>
            </div>
            <p className="text-2xs text-muted">
              Comma-separated topic names that start this workflow.
            </p>
            <Input
              value={topicsInput}
              onChange={(e) => setTopicsInput(e.target.value)}
              placeholder="e.g. orders.created, daily.tick"
              disabled={!detail.mine}
            />
            {detail.mine && (
              <Button type="submit" size="sm" variant="secondary" disabled={savingTriggers}>
                {savingTriggers ? "Saving…" : "Save triggers"}
              </Button>
            )}
          </form>

          {/* Workflow Data Access (Item 8) */}
          {!standalone && isWorkspaceAdmin && dataAccess && (
            <div className="space-y-3 border-t border-border pt-4">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted">
                  <ShieldCheck className="size-3.5" />
                  <span>Data access (v{detail.latest_version})</span>
                </div>
                <Badge tone={dataAccess.approved ? "success" : "neutral"}>
                  {dataAccess.approved ? "Approved" : "Not approved"}
                </Badge>
              </div>
              <p className="text-2xs text-muted">
                Whoever can start an approved workflow can make its agents read what the workspace
                identity was granted.
              </p>
              {dataAccess.agents.length > 0 && (
                <div className="space-y-2">
                  {dataAccess.agents.map((a) => (
                    <div
                      key={`${a.agent_id}-${a.version}`}
                      className="rounded-lg border border-border bg-card p-2.5 text-2xs"
                    >
                      <div className="font-medium text-foreground">
                        {a.name} <span className="font-mono text-muted">v{a.version}</span>
                      </div>
                      <div className="mt-1 text-muted">
                        Tools: {a.tools.length ? a.tools.join(", ") : "None"}
                      </div>
                      <div className="text-muted">
                        Catalogs: {a.catalogs.length ? a.catalogs.join(", ") : "None"}
                      </div>
                    </div>
                  ))}
                </div>
              )}
              <div className="flex gap-2">
                {dataAccess.approved ? (
                  <Button
                    size="sm"
                    variant="secondary"
                    disabled={accessBusy}
                    onClick={() => void handleDataAccess(false)}
                  >
                    Revoke access
                  </Button>
                ) : (
                  <Button
                    size="sm"
                    disabled={accessBusy}
                    onClick={() => void handleDataAccess(true)}
                  >
                    Approve data access
                  </Button>
                )}
              </div>
            </div>
          )}
        </aside>
      </div>

      <Dialog open={runOpen} onOpenChange={setRunOpen}>
        <DialogContent title={`Start ${detail.name}`}>
          <form onSubmit={handleStartRun} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Input (JSON)</label>
              <Textarea
                value={runInputJson}
                onChange={(e) => setRunInputJson(e.target.value)}
                rows={5}
                className="font-mono text-xs"
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setRunOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={startingRun}>
                {startingRun ? "Starting…" : "Start run"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}

export function WorkflowsWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("id");

  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [workflows, setWorkflows] = useState<WorkflowView[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    if (!api || selectedId) return;
    let cancelled = false;
    setLoading(true);
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/workflows", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setWorkflows(res.data.items);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, selectedId]);

  if (selectedId) {
    return <WorkflowDetailView workflowId={selectedId} />;
  }

  const columns: Column<WorkflowView>[] = [
    {
      key: "name",
      header: "Workflow",
      width: "fill",
      cell: (w) => (
        <div className="flex items-center gap-2 font-medium text-foreground">
          <GitBranch className="text-muted" />
          <span>{w.name}</span>
        </div>
      ),
    },
    {
      key: "status",
      header: "Status",
      cell: (w) =>
        w.published_version > 0 ? (
          <Badge tone="success">Published v{w.published_version}</Badge>
        ) : (
          <Badge>Draft</Badge>
        ),
    },
    {
      key: "latest",
      header: "Latest",
      cell: (w) => <span className="font-mono text-xs text-muted">v{w.latest_version}</span>,
    },
    {
      key: "updated",
      header: "Updated",
      cell: (w) => <span className="text-xs text-muted">{formatTime(w.updated_ms)}</span>,
    },
  ];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <h1 className="text-sm font-semibold text-foreground">Workflows</h1>
        <Link href="/workflows/new">
          <Button size="sm">
            <Plus />
            <span>Create workflow</span>
          </Button>
        </Link>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        {loading && workflows.length === 0 ? (
          <p className="text-sm text-muted">Loading workflows…</p>
        ) : workflows.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">No workflows yet</p>
            <p className="mt-1 text-xs text-muted">
              Chain agents and approval gates into repeatable multi-step workflows.
            </p>
            <Link href="/workflows/new" className="mt-4 inline-block">
              <Button size="sm">Create workflow</Button>
            </Link>
          </div>
        ) : (
          <DataTable
            rows={workflows}
            columns={columns}
            rowKey={(w) => w.id}
            onOpen={(w) => router.push(`/workflows?id=${encodeURIComponent(w.id)}`)}
          />
        )}
      </div>
    </div>
  );
}
