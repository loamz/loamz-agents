import { Link } from "@/src/lib/router";
import { useCallback, useEffect, useState } from "react";
import { Check, CheckSquare, RefreshCw, X } from "lucide-react";
import { Badge, Button, Input, Page, PageEmpty, toast } from "@/src/design";
import { formatProblem, formatTime, type ApprovalView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

/** Where a question is asked: in a step of a workflow run, or in a conversation. */
function where(item: ApprovalView) {
  const { step, call } = item;
  if (step) {
    return {
      href: `/workflows/run?id=${encodeURIComponent(step.run_id)}`,
      name: step.workflow_name,
      badge: `step “${step.step_id}”`,
      who: `Started by ${step.started_by} · `,
      open: "See the run",
    };
  }
  return {
    href: `/chat/?thread=${encodeURIComponent(item.conversation_id ?? "")}`,
    name: "Conversation",
    badge: call?.tool ?? "question",
    who: "",
    open: "Open the conversation",
  };
}

export function ApprovalsWorkspace() {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [items, setItems] = useState<ApprovalView[]>([]);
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

  const decide = async (item: ApprovalView, approve: boolean) => {
    if (!api) return;
    const key = item.id;
    setBusyKey(key);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/approvals/{id}", {
        params: { path: { ws: workspace, id: item.id } },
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
      subtitle="When an agent or a workflow asks you to approve something, it shows here."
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
          Agents and workflow runs that wait for your decision appear here.
        </PageEmpty>
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border bg-card">
          {items.map((item) => {
            const key = item.id;
            const busy = busyKey === key;
            const place = where(item);
            return (
              <li key={key} className="space-y-3 px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <Link
                        href={place.href}
                        className="truncate text-sm font-medium text-foreground hover:underline"
                      >
                        {place.name}
                      </Link>
                      <Badge tone="warning">{place.badge}</Badge>
                    </div>
                    <p className="mt-0.5 text-xs text-muted">
                      {item.question} · {place.who}waiting since {formatTime(item.waiting_since_ms)}
                    </p>
                  </div>
                  <Button variant="ghost" size="sm" asChild>
                    <Link href={place.href}>{place.open}</Link>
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
