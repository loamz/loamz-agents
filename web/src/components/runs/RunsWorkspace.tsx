import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter } from "@/src/lib/router";
import { useCallback, useMemo, useState } from "react";
import { Activity, GitBranch, MessageSquare, RefreshCw } from "lucide-react";
import { Badge, Button, DataTable, Page, PageEmpty, type Column } from "@/src/design";
import { formatTime } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { usePeople } from "@/src/lib/people";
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
  const { workspace, serverMe } = useAuth();
  const api = useAgentsApi();

  const [rows, setRows] = useState<UnifiedRunRow[]>([]);

  // Conversations are only ever the person's own.
  const myself = serverMe?.subject ?? "";
  const { nameOf } = usePeople();

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [wfRes, thRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/workflow-runs", {
          params: { path: { ws: workspace } },
        }),
        api.GET("/api/v1/workspaces/{ws}/sessions", {
          params: { path: { ws: workspace } },
        }),
      ]);

      const combined: UnifiedRunRow[] = [];
      for (const r of requireData(wfRes, "Could not load workflow runs").items) {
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
      for (const t of requireData(thRes, "Could not load conversations").items) {
        combined.push({
          key: `chat:${t.id}`,
          kind: "chat",
          title: t.title || "Conversation",
          state: "conversation",
          who: myself,
          timeMs: t.updated_ms || t.created_ms,
          href: `/chat?thread=${encodeURIComponent(t.id)}`,
        });
      }
      combined.sort((a, b) => b.timeMs - a.timeMs);
      if (isCurrent()) setRows(combined);
    },
    [api, workspace, myself],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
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
        cell: (r) => <span className="text-xs text-muted">{nameOf(r.who) ?? "Another member"}</span>,
      },
      {
        key: "time",
        header: "Time",
        cell: (r) => <span className="text-xs text-muted">{formatTime(r.timeMs)}</span>,
      },
    ],
    [nameOf],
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
      {loadError ? (
        <LoadError message={loadError} retry={load} />
      ) : loading && rows.length === 0 ? (
        <p className="text-sm text-muted">Loading runs…</p>
      ) : rows.length === 0 ? (
        <PageEmpty icon={Activity} title="No runs yet">
          Conversation runs and workflow runs appear here newest first.
        </PageEmpty>
      ) : (
        <DataTable rows={rows} columns={columns} rowKey={(r) => r.key} onOpen={(r) => router.push(r.href)} />
      )}
    </Page>
  );
}
