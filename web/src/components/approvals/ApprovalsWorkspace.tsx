"use client";

import { Link } from "@/src/lib/router";
import { useCallback, useEffect, useState } from "react";
import { Check, CheckSquare, RefreshCw, X } from "lucide-react";
import { Badge, Button, Input, Page, PageEmpty, toast } from "@/src/design";
import { formatProblem, formatTime, type WaitingView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function ApprovalsWorkspace() {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [items, setItems] = useState<WaitingView[]>([]);
  const [loading, setLoading] = useState(true);
  const [comments, setComments] = useState<Record<string, string>>({});
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/approvals", {
        params: { path: { ws: workspace } },
      });
      if (res.data) setItems(res.data.items);
    } finally {
      setLoading(false);
    }
  }, [api, workspace]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/approvals", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setItems(res.data.items);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace]);

  const decide = async (item: WaitingView, approve: boolean) => {
    if (!api) return;
    const key = `${item.run_id}:${item.step_id}`;
    setBusyKey(key);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflow-runs/{run}/steps/{step}/decision", {
        params: { path: { ws: workspace, run: item.run_id, step: item.step_id } },
        body: {
          approve,
          comment: comments[key]?.trim() || undefined,
        },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not record decision"));
        return;
      }
      toast.success(approve ? "Approved" : "Refused");
      await load();
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <Page
      title="Approvals"
      subtitle="When a workflow asks you to approve a step, it shows here."
      actions={
        <div className="flex items-center gap-2">
          {items.length > 0 && <Badge tone="accent">{items.length}</Badge>}
          <Button variant="ghost" size="icon" onClick={() => void load()} aria-label="Refresh">
            <RefreshCw />
          </Button>
        </div>
      }
    >
      {loading && items.length === 0 ? (
        <p className="text-sm text-muted">Loading approvals…</p>
      ) : items.length === 0 ? (
        <PageEmpty icon={CheckSquare} title="Nothing waits for you">
          Workflow runs paused at an approval step appear here.
        </PageEmpty>
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border bg-card">
          {items.map((item) => {
            const key = `${item.run_id}:${item.step_id}`;
            const busy = busyKey === key;
            return (
              <li key={key} className="space-y-3 px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <Link
                        href={`/workflows/run?id=${encodeURIComponent(item.run_id)}`}
                        className="truncate text-sm font-medium text-foreground hover:underline"
                      >
                        {item.workflow_name}
                      </Link>
                      <Badge tone="warning">step “{item.step_id}”</Badge>
                    </div>
                    <p className="mt-0.5 text-xs text-muted">
                      Started by {item.started_by} · waiting since {formatTime(item.waiting_since_ms)}
                    </p>
                  </div>
                  <Button variant="ghost" size="sm" asChild>
                    <Link href={`/workflows/run?id=${encodeURIComponent(item.run_id)}`}>
                      See the run
                    </Link>
                  </Button>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <Input
                    value={comments[key] ?? ""}
                    onChange={(e) => setComments((c) => ({ ...c, [key]: e.target.value }))}
                    placeholder="Optional comment…"
                    maxLength={500}
                    className="min-w-48 flex-1"
                  />
                  <Button
                    size="md"
                    variant="secondary"
                    disabled={busy}
                    onClick={() => void decide(item, false)}
                  >
                    <X />
                    <span>Refuse</span>
                  </Button>
                  <Button
                    size="md"
                    variant="primary"
                    disabled={busy}
                    onClick={() => void decide(item, true)}
                  >
                    <Check />
                    <span>Approve</span>
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </Page>
  );
}
