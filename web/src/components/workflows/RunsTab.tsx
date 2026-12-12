"use client";

import { Link } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Ban, Check, ExternalLink, RefreshCw, X } from "lucide-react";
import { Badge, Button, DataTable, Input, confirmAction, toast, type Column } from "@/src/design";
import { Markdown } from "@/src/components/Markdown";
import { formatProblem, formatTime, type RunView, type Step, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { stateTone } from "@/src/lib/state-tone";
import { WorkflowGraph, type Mark } from "./WorkflowGraph";
import { runLabel } from "./model";

const short = (id: string) => id.replace(/^run[_-]?/i, "").slice(0, 8);

const stateDescription: Record<string, string> = {
  pending: "Not reached yet.",
  running: "Running now.",
  awaiting_approval: "Waiting for an approval.",
  succeeded: "Succeeded",
  failed: "Failed",
  skipped: "Skipped",
};

export function RunsTab({
  workflow,
  agentNames,
  initialRunId,
}: {
  workflow: WorkflowDetail;
  agentNames: Record<string, string>;
  initialRunId?: string | null;
}) {
  const [selectedRunId, setSelectedRunId] = useState<string | null>(initialRunId ?? null);

  if (selectedRunId) {
    return (
      <InlineRunView
        runId={selectedRunId}
        definition={workflow.definition ?? null}
        agentNames={agentNames}
        onBack={() => setSelectedRunId(null)}
      />
    );
  }

  return <RunList workflowId={workflow.id} onSelect={setSelectedRunId} />;
}

function RunList({ workflowId, onSelect }: { workflowId: string; onSelect: (runId: string) => void }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [runs, setRuns] = useState<RunView[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    if (!api) return;
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/workflow-runs", {
        params: { path: { ws: workspace } },
      });
      if (res.data) {
        setRuns(res.data.items.filter((r) => r.workflow_id === workflowId));
      }
    } finally {
      setLoading(false);
    }
  }, [api, workspace, workflowId]);

  useEffect(() => {
    void load();
    const t = setInterval(() => void load(), 4000);
    return () => clearInterval(t);
  }, [load]);

  const columns: Column<RunView>[] = [
    {
      key: "started",
      header: "Started",
      width: "fill",
      cell: (r) => <span className="text-foreground">{formatTime(r.created_ms)}</span>,
    },
    {
      key: "run",
      header: "Run",
      cell: (r) => <span className="font-mono text-xs text-muted">{short(r.id)}</span>,
    },
    {
      key: "version",
      header: "Version",
      cell: (r) => <span className="tabular-nums text-muted">v{r.version}</span>,
    },
    {
      key: "started_by",
      header: "Started by",
      cell: (r) => <span className="text-muted">{r.started_by}</span>,
    },
    {
      key: "state",
      header: "State",
      cell: (r) => (
        <Badge tone={stateTone(r.state)}>{runLabel[r.state] ?? r.state}</Badge>
      ),
    },
  ];

  if (loading && runs.length === 0) {
    return <p className="text-sm text-muted">Loading runs…</p>;
  }

  return (
    <DataTable
      rows={runs}
      columns={columns}
      rowKey={(r) => r.id}
      onOpen={(r) => onSelect(r.id)}
      empty="No runs yet. Press Run to start one."
    />
  );
}

function InlineRunView({
  runId,
  definition,
  agentNames,
  onBack,
}: {
  runId: string;
  definition: WorkflowDetail["definition"];
  agentNames: Record<string, string>;
  onBack: () => void;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [run, setRun] = useState<RunView | null>(null);
  const [loading, setLoading] = useState(true);
  const [selectedStep, setSelectedStep] = useState<string | null>(null);
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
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

  const steps: Step[] = useMemo(() => {
    if (definition?.steps?.length) return definition.steps;
    return (run?.steps ?? []).map((s) => ({
      id: s.id,
      kind: "agent" as const,
      agent_id: "",
      prompt: "",
      needs: [],
    }));
  }, [definition, run]);

  const marks = useMemo(() => {
    const out: Record<string, Mark | undefined> = {};
    for (const s of run?.steps ?? []) {
      out[s.id] = s.state as Mark;
    }
    return out;
  }, [run]);

  const chosen =
    selectedStep ??
    run?.steps.find((s) => s.state === "failed" || s.state === "awaiting_approval")?.id ??
    run?.steps[0]?.id ??
    null;
  const outcome = run?.steps.find((s) => s.id === chosen);

  const handleCancel = async () => {
    if (!api || !run) return;
    const ok = await confirmAction({
      title: "Cancel this run?",
      description: "Steps that already finished stay finished.",
      confirmLabel: "Cancel run",
      danger: true,
    });
    if (!ok) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/workflow-runs/{run}/cancel", {
      params: { path: { ws: workspace, run: run.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not cancel run"));
      return;
    }
    toast.success("Run cancelled");
    await load();
  };

  const decide = async (stepId: string, approve: boolean) => {
    if (!api || !run) return;
    setBusy(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflow-runs/{run}/steps/{step}/decision", {
        params: { path: { ws: workspace, run: run.id, step: stepId } },
        body: { approve, comment: comment.trim() || undefined },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not record decision"));
        return;
      }
      toast.success(approve ? "Approved" : "Refused");
      setComment("");
      await load();
    } finally {
      setBusy(false);
    }
  };

  if (loading && !run) {
    return (
      <div className="space-y-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <ArrowLeft />
          <span>All runs</span>
        </Button>
        <p className="text-sm text-muted">Loading run…</p>
      </div>
    );
  }

  if (!run) {
    return (
      <div className="space-y-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <ArrowLeft />
          <span>All runs</span>
        </Button>
        <p className="text-sm text-muted">Run not found.</p>
      </div>
    );
  }

  const hasWaiting = run.steps.some((s) => s.state === "awaiting_approval");

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <ArrowLeft />
          <span>All runs</span>
        </Button>
        <Badge tone={hasWaiting ? "warning" : stateTone(run.state)}>
          {hasWaiting ? "Waiting for approval" : (runLabel[run.state] ?? run.state)}
        </Badge>
        <span className="text-xs text-muted">
          Run <span className="font-mono">{short(run.id)}</span> · v{run.version} · Started by {run.started_by} ·{" "}
          {formatTime(run.created_ms)}
        </span>
        <span className="flex-1" />
        <Button size="sm" variant="ghost" onClick={() => void load()} aria-label="Refresh run">
          <RefreshCw />
        </Button>
        <Button size="sm" variant="secondary" asChild>
          <Link href={`/workflows/run?id=${encodeURIComponent(run.id)}`}>
            <ExternalLink />
            <span>Full run view</span>
          </Link>
        </Button>
        {run.state === "running" && (
          <Button size="sm" variant="secondary" onClick={() => void handleCancel()}>
            <Ban />
            <span>Cancel run</span>
          </Button>
        )}
      </div>

      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_22rem]">
        <WorkflowGraph
          steps={steps}
          agents={agentNames}
          selected={chosen}
          onSelect={setSelectedStep}
          marks={marks}
        />
        <aside className="space-y-3 rounded-lg border border-border bg-card p-4">
          {chosen && outcome ? (
            <>
              <div className="flex items-center justify-between gap-2">
                <p className="font-mono text-sm font-semibold text-foreground">{outcome.id}</p>
                <Badge tone={stateTone(outcome.state)}>{outcome.state}</Badge>
              </div>
              <p className="text-xs text-muted">
                {stateDescription[outcome.state] ?? outcome.state}
                {outcome.attempt > 1 ? ` · attempt ${outcome.attempt}` : ""}
                {outcome.decided_by ? ` · decided by ${outcome.decided_by}` : ""}
              </p>
              {outcome.error && (
                <p
                  className="whitespace-pre-wrap rounded-md border border-danger/30 bg-danger/10 p-2 font-mono text-xs text-danger"
                  role="alert"
                >
                  {outcome.error}
                </p>
              )}
              {outcome.output && (
                <div className="max-h-80 overflow-auto rounded-md border border-border bg-surface p-3">
                  <Markdown text={outcome.output} className="text-xs" />
                </div>
              )}
              {outcome.state === "awaiting_approval" && (
                <div className="space-y-2 border-t border-border pt-3">
                  <Input
                    placeholder="Optional comment…"
                    value={comment}
                    maxLength={500}
                    onChange={(e) => setComment(e.target.value)}
                  />
                  <div className="flex gap-2">
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={busy}
                      onClick={() => void decide(outcome.id, false)}
                    >
                      <X />
                      <span>Refuse</span>
                    </Button>
                    <Button
                      size="sm"
                      variant="primary"
                      disabled={busy}
                      onClick={() => void decide(outcome.id, true)}
                    >
                      <Check />
                      <span>Approve</span>
                    </Button>
                  </div>
                </div>
              )}
            </>
          ) : (
            <p className="text-xs text-muted">Select a step to see what it did.</p>
          )}
        </aside>
      </div>
    </div>
  );
}
