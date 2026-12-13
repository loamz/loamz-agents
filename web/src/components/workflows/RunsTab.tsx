import { useWorkflowRun } from "./useWorkflowRun";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Link } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Ban, Check, ExternalLink, RefreshCw, X } from "lucide-react";
import { Badge, Button, DataTable, Input, confirmAction, toast, type Column } from "@/src/design";
import { Markdown } from "@/src/components/Markdown";
import { formatProblem, formatTime, type RunView, type Step, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { usePeople } from "@/src/lib/people";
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
  const { nameOf } = usePeople();
  const api = useAgentsApi();

  const [runs, setRuns] = useState<RunView[]>([]);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/workflow-runs", {
        params: { path: { ws: workspace } },
      });
      if (isCurrent())
        setRuns(
          requireData(result, "Could not load runs").items.filter((run) => run.workflow_id === workflowId),
        );
    },
    [api, workspace, workflowId],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  useEffect(() => {
    if (loading || loadError) return;
    const timer = setTimeout(() => void load(), 4000);
    return () => clearTimeout(timer);
  }, [loading, loadError, load]);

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
      cell: (r) => <span className="text-muted">{nameOf(r.started_by) ?? "Another member"}</span>,
    },
    {
      key: "state",
      header: "State",
      cell: (r) => <Badge tone={stateTone(r.state)}>{runLabel[r.state] ?? r.state}</Badge>,
    },
  ];

  if (loadError) return <LoadError message={loadError} retry={load} />;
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
  const { byWhom } = usePeople();
  const api = useAgentsApi();

  const { run, loading, load, loadError } = useWorkflowRun(runId);
  const [selectedStep, setSelectedStep] = useState<string | null>(null);
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);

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

  const handleStop = async () => {
    if (!api || !run) return;
    const ok = await confirmAction({
      title: "Stop this run?",
      description: "Steps that already finished stay finished; what its agents are doing is stopped.",
      confirmLabel: "Stop run",
      danger: true,
    });
    if (!ok) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/workflow-runs/{run}/stop", {
      params: { path: { ws: workspace, run: run.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not stop run"));
      return;
    }
    toast.success("Run stopped");
    await load();
  };

  const decide = async (stepId: string, approve: boolean) => {
    if (!api || !run) return;
    setBusy(true);
    try {
      const asked = run.approvals.find((a) => a.step?.step_id === stepId);
      if (!asked) return;
      const res = await api.POST("/api/v1/workspaces/{ws}/approvals/{id}", {
        params: { path: { ws: workspace, id: asked.id } },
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

  if (loadError) return <LoadError message={loadError} retry={load} />;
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
          Run <span className="font-mono">{short(run.id)}</span> · v{run.version} · Started {byWhom(run.started_by)}{" "}
          · {formatTime(run.created_ms)}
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
          <Button size="sm" variant="secondary" onClick={() => void handleStop()}>
            <Ban />
            <span>Stop run</span>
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
                {outcome.decided_by ? ` · decided ${byWhom(outcome.decided_by)}` : ""}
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
