"use client";

import Link from "next/link";
import { useCallback, useEffect, useState } from "react";
import { Check, CheckSquare, RefreshCw, X } from "lucide-react";
import { Badge, Button, Input, toast } from "@/src/design";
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
    void load();
  }, [load]);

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
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex items-center gap-2">
          <h1 className="text-sm font-semibold text-foreground">Approvals</h1>
          <Badge>{items.length}</Badge>
        </div>
        <Button size="sm" variant="ghost" onClick={() => void load()} aria-label="Refresh">
          <RefreshCw />
        </Button>
      </header>

      <div className="flex-1 space-y-4 overflow-y-auto p-6">
        {loading && items.length === 0 ? (
          <p className="text-sm text-muted">Loading approvals…</p>
        ) : items.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <CheckSquare className="mx-auto mb-2 text-muted" />
            <p className="text-sm font-medium text-foreground">No waiting approvals</p>
            <p className="mt-1 text-xs text-muted">
              Workflow runs paused at an approval step appear here.
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {items.map((item) => {
              const key = `${item.run_id}:${item.step_id}`;
              const busy = busyKey === key;
              return (
                <div key={key} className="rounded-xl border border-border bg-card p-4 space-y-3">
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="flex items-center gap-2">
                        <Link
                          href={`/workflows/run?id=${encodeURIComponent(item.run_id)}`}
                          className="text-sm font-semibold text-foreground hover:underline"
                        >
                          {item.workflow_name}
                        </Link>
                        <Badge tone="warning">Step: {item.step_id}</Badge>
                      </div>
                      <div className="mt-0.5 text-2xs text-muted">
                        Started by {item.started_by} · waiting since{" "}
                        {formatTime(item.waiting_since_ms)}
                      </div>
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      value={comments[key] ?? ""}
                      onChange={(e) => setComments((c) => ({ ...c, [key]: e.target.value }))}
                      placeholder="Optional comment…"
                      className="min-w-48 flex-1"
                    />
                    <Button
                      size="sm"
                      variant="secondary"
                      disabled={busy}
                      onClick={() => void decide(item, false)}
                    >
                      <X />
                      <span>Refuse</span>
                    </Button>
                    <Button size="sm" disabled={busy} onClick={() => void decide(item, true)}>
                      <Check />
                      <span>Approve</span>
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
