"use client";

import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useState } from "react";
import { RefreshCw, Waypoints, XOctagon } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DetailBlock,
  DetailRow,
  ObjectHeader,
  PageEmpty,
  WithRail,
  confirmAction,
  toast,
} from "@/src/design";
import { Markdown } from "@/src/components/Markdown";
import { formatProblem, formatTime, type RunView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { stateTone } from "@/src/lib/state-tone";
import { runLabel } from "./model";

export function WorkflowRunView() {
  const router = useRouter();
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
    if (run?.state !== "running") return;
    const t = setInterval(() => void load(), 2500);
    return () => clearInterval(t);
  }, [run?.state, load]);

  const handleCancel = async () => {
    if (!api || !runId) return;
    const ok = await confirmAction({
      title: "Cancel this run?",
      description: "Steps that already finished stay finished.",
      confirmLabel: "Cancel run",
      danger: true,
    });
    if (!ok) return;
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
      <Body>
        <PageEmpty icon={Waypoints} title="Missing run ID" />
      </Body>
    );
  }

  if (loading && !run) {
    return (
      <Body>
        <p className="text-sm text-muted">Loading run…</p>
      </Body>
    );
  }

  if (!run) {
    return (
      <Body>
        <PageEmpty
          icon={Waypoints}
          title="Run not found"
          action={
            <Button variant="secondary" onClick={() => router.push("/runs")}>
              Back to Runs
            </Button>
          }
        />
      </Body>
    );
  }

  const active = run.state === "running";

  return (
    <Body>
      <ObjectHeader
        crumbs={[
          { label: "Workflows", onClick: () => router.push("/workflows") },
          {
            label: run.workflow_name,
            onClick: () => router.push(`/workflows?id=${encodeURIComponent(run.workflow_id)}&tab=runs`),
          },
          { label: run.id.slice(0, 8) },
        ]}
        icon={Waypoints}
        title={`${run.workflow_name} (v${run.version})`}
        tools={<Badge tone={stateTone(run.state)}>{runLabel[run.state] ?? run.state}</Badge>}
        actions={
          <>
            <Button size="md" variant="ghost" onClick={() => void load()} aria-label="Refresh">
              <RefreshCw />
            </Button>
            {active && (
              <Button size="md" variant="secondary" onClick={() => void handleCancel()}>
                <XOctagon />
                <span>Cancel run</span>
              </Button>
            )}
          </>
        }
      />

      <WithRail
        rail={
          <div className="rounded-lg border border-border bg-card p-4">
            <DetailBlock title="Run details">
              <DetailRow label="Run ID">
                <span className="font-mono text-xs">{run.id}</span>
              </DetailRow>
              <DetailRow label="Version">
                <span className="tabular-nums">v{run.version}</span>
              </DetailRow>
              <DetailRow label="Started by">{run.started_by}</DetailRow>
              <DetailRow label="Started">{formatTime(run.created_ms)}</DetailRow>
              <DetailRow label="Finished">{formatTime(run.finished_ms)}</DetailRow>
            </DetailBlock>
          </div>
        }
      >
        <section className="space-y-3">
          <h2 className="text-xs font-semibold uppercase tracking-wide text-muted">
            Steps ({run.steps.length})
          </h2>
          <div className="space-y-3">
            {run.steps.map((s) => (
              <div key={s.id} className="space-y-2 rounded-lg border border-border bg-card p-4 text-xs">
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
                  <div className="max-h-96 overflow-auto rounded-md border border-border bg-surface p-3">
                    <Markdown text={s.output} className="text-xs" />
                  </div>
                )}
              </div>
            ))}
          </div>
        </section>
      </WithRail>
    </Body>
  );
}
