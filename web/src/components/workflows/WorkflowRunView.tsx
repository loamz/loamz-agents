"use client";

import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { ArrowLeft, RefreshCw, XOctagon } from "lucide-react";
import { Badge, Button, toast } from "@/src/design";
import { formatProblem, formatTime, type RunView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

function stateTone(state: string): "success" | "danger" | "warning" | "neutral" {
  if (state === "succeeded") return "success";
  if (state === "failed" || state === "cancelled" || state === "rejected") return "danger";
  if (state === "waiting" || state === "running") return "warning";
  return "neutral";
}

export function WorkflowRunView() {
  const searchParams = useSearchParams();
  const runId = searchParams.get("id");
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [run, setRun] = useState<RunView | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    if (!api || !runId) return;
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/workflow-runs/{run}", {
        params: { path: { ws: workspace, run: runId } },
      });
      if (res.data) setRun(res.data);
    } finally {
      setLoading(false);
    }
  }, [api, workspace, runId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!run || !["running", "waiting", "pending"].includes(run.state)) return;
    const t = setInterval(() => void load(), 2500);
    return () => clearInterval(t);
  }, [run, load]);

  const handleCancel = async () => {
    if (!api || !runId) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/workflow-runs/{run}/cancel", {
      params: { path: { ws: workspace, run: runId } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not cancel run"));
      return;
    }
    toast.success("Run cancelled");
    await load();
  };

  if (!runId) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted">
        Missing run ID.
      </div>
    );
  }

  if (loading && !run) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted">
        Loading run…
      </div>
    );
  }

  if (!run) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-6">
        <p className="text-sm text-muted">Run not found.</p>
        <Link href="/runs">
          <Button variant="secondary">Back to Runs</Button>
        </Link>
      </div>
    );
  }

  const active = ["running", "waiting", "pending"].includes(run.state);

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex min-w-0 items-center gap-2.5">
          <Link
            href={`/workflows?id=${encodeURIComponent(run.workflow_id)}`}
            aria-label="Back to workflow"
            className="flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
          >
            <ArrowLeft />
          </Link>
          <h1 className="truncate text-sm font-semibold text-foreground">
            {run.workflow_name} (v{run.version})
          </h1>
          <Badge tone={stateTone(run.state)}>{run.state}</Badge>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="ghost" onClick={() => void load()} aria-label="Refresh">
            <RefreshCw />
          </Button>
          {active && (
            <Button size="sm" variant="secondary" onClick={() => void handleCancel()}>
              <XOctagon />
              <span>Cancel run</span>
            </Button>
          )}
        </div>
      </header>

      <div className="flex-1 space-y-6 overflow-y-auto p-6">
        <div className="flex flex-wrap gap-6 rounded-xl border border-border bg-card p-4 text-xs">
          <div>
            <div className="text-2xs text-muted">Run ID</div>
            <div className="font-mono text-foreground">{run.id}</div>
          </div>
          <div>
            <div className="text-2xs text-muted">Started by</div>
            <div className="text-foreground">{run.started_by}</div>
          </div>
          <div>
            <div className="text-2xs text-muted">Started</div>
            <div className="text-foreground">{formatTime(run.created_ms)}</div>
          </div>
          <div>
            <div className="text-2xs text-muted">Finished</div>
            <div className="text-foreground">{formatTime(run.finished_ms)}</div>
          </div>
        </div>

        <section className="space-y-3">
          <h2 className="text-xs font-semibold uppercase tracking-wide text-muted">
            Steps ({run.steps.length})
          </h2>
          <div className="space-y-3">
            {run.steps.map((s) => (
              <div key={s.id} className="rounded-xl border border-border bg-card p-4 text-xs space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="font-mono font-semibold text-foreground">{s.id}</span>
                    <Badge tone={stateTone(s.state)}>{s.state}</Badge>
                    <span className="text-2xs text-muted">attempt {s.attempt}</span>
                  </div>
                  {s.decided_by && (
                    <span className="text-2xs text-muted">Decided by {s.decided_by}</span>
                  )}
                </div>
                {s.error && (
                  <pre className="whitespace-pre-wrap rounded-md border border-danger/30 bg-danger/10 p-2 font-mono text-2xs text-danger">
                    {s.error}
                  </pre>
                )}
                {s.output && (
                  <pre className="max-h-64 overflow-auto whitespace-pre-wrap rounded-md bg-code p-3 font-mono text-2xs text-code-foreground">
                    {s.output}
                  </pre>
                )}
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
