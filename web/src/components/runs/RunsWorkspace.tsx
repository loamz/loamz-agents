"use client";

import { useRouter } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Activity, GitBranch, MessageSquare, RefreshCw } from "lucide-react";
import { Badge, Button, DataTable, Page, PageEmpty, type Column } from "@/src/design";
import { formatTime } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { stateTone } from "@/src/lib/state-tone";

interface UnifiedRunRow {
  key: string;
  kind: "workflow" | "chat";
  title: string;
  state: string;
  who: string;
  timeMs: number;
  href: string;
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
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const [wfRes, thRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/workflow-runs", {
            params: { path: { ws: workspace } },
          }),
          api.GET("/api/v1/workspaces/{ws}/threads", {
            params: { path: { ws: workspace } },
          }),
        ]);
        if (cancelled) return;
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
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, callerLabel]);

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
    <Page
      title="Runs"
      subtitle="What your agents and workflows did lately."
      actions={
        <Button variant="secondary" onClick={() => void load()} aria-label="Refresh">
          <RefreshCw />
          <span>Refresh</span>
        </Button>
      }
    >
      {loading && rows.length === 0 ? (
        <p className="text-sm text-muted">Loading runs…</p>
      ) : rows.length === 0 ? (
        <PageEmpty icon={Activity} title="No runs yet">
          Conversation runs and workflow runs appear here newest first.
        </PageEmpty>
      ) : (
        <DataTable
          rows={rows}
          columns={columns}
          rowKey={(r) => r.key}
          onOpen={(r) => router.push(r.href)}
        />
      )}
    </Page>
  );
}
