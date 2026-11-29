"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { GitBranch, MessageSquare, RefreshCw } from "lucide-react";
import { Badge, Button, DataTable, type Column } from "@/src/design";
import { formatTime } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface UnifiedRunRow {
  key: string;
  kind: "workflow" | "chat";
  title: string;
  state: string;
  who: string;
  timeMs: number;
  href: string;
}

function stateTone(state: string): "success" | "danger" | "warning" | "neutral" {
  if (state === "succeeded") return "success";
  if (state === "failed" || state === "cancelled" || state === "rejected") return "danger";
  if (state === "waiting" || state === "running") return "warning";
  return "neutral";
}

export function RunsWorkspace() {
  const router = useRouter();
  const { workspace, me, serverMe } = useAuth();
  const api = useAgentsApi();

  const [rows, setRows] = useState<UnifiedRunRow[]>([]);
  const [loading, setLoading] = useState(true);

  const callerLabel = serverMe?.name || me?.name || me?.email || "You";

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const [wfRes, thRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/workflow-runs", {
          params: { path: { ws: workspace } },
        }),
        api.GET("/api/v1/workspaces/{ws}/threads", {
          params: { path: { ws: workspace } },
        }),
      ]);

      const combined: UnifiedRunRow[] = [];
      for (const r of wfRes.data?.items ?? []) {
        combined.push({
          key: `wf:${r.id}`,
          kind: "workflow",
          title: `${r.workflow_name} (v${r.version})`,
          state: r.state,
          who: r.started_by,
          timeMs: r.created_ms,
          href: `/workflows/run?id=${encodeURIComponent(r.id)}`,
        });
      }
      for (const t of thRes.data?.items ?? []) {
        combined.push({
          key: `chat:${t.id}`,
          kind: "chat",
          title: t.title || "Conversation",
          state: "conversation",
          who: callerLabel,
          timeMs: t.updated_ms || t.created_ms,
          href: `/chat?thread=${encodeURIComponent(t.id)}`,
        });
      }
      combined.sort((a, b) => b.timeMs - a.timeMs);
      setRows(combined);
    } finally {
      setLoading(false);
    }
  }, [api, workspace, callerLabel]);

  useEffect(() => {
    void load();
  }, [load]);

  const columns: Column<UnifiedRunRow>[] = useMemo(
    () => [
      {
        key: "kind",
        header: "Type",
        cell: (r) => (
          <div className="flex items-center gap-1.5 text-xs text-muted">
            {r.kind === "workflow" ? <GitBranch /> : <MessageSquare />}
            <span>{r.kind === "workflow" ? "Workflow" : "Chat"}</span>
          </div>
        ),
      },
      {
        key: "title",
        header: "Name",
        width: "fill",
        cell: (r) => <span className="font-medium text-foreground">{r.title}</span>,
      },
      {
        key: "state",
        header: "State",
        cell: (r) => <Badge tone={stateTone(r.state)}>{r.state}</Badge>,
      },
      {
        key: "who",
        header: "Who",
        cell: (r) => <span className="text-xs text-muted">{r.who}</span>,
      },
      {
        key: "time",
        header: "Time",
        cell: (r) => <span className="text-xs text-muted">{formatTime(r.timeMs)}</span>,
      },
    ],
    [],
  );

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <h1 className="text-sm font-semibold text-foreground">Runs</h1>
        <Button size="sm" variant="ghost" onClick={() => void load()} aria-label="Refresh">
          <RefreshCw />
        </Button>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        {loading && rows.length === 0 ? (
          <p className="text-sm text-muted">Loading runs…</p>
        ) : rows.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">No runs yet</p>
            <p className="mt-1 text-xs text-muted">
              Conversation runs and workflow runs appear here newest first.
            </p>
          </div>
        ) : (
          <DataTable
            rows={rows}
            columns={columns}
            rowKey={(r) => r.key}
            onOpen={(r) => router.push(r.href)}
          />
        )}
      </div>
    </div>
  );
}
