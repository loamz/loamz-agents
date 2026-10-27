import { ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Page, PageEmpty } from "../design";
import type { AgentsApi, ToolApproval } from "./api";

export function ApprovalsPage({
  api,
  onOpenThread,
}: {
  api: AgentsApi;
  onOpenThread?: (threadId: string) => void;
}) {
  const [approvals, setApprovals] = useState<ToolApproval[]>([]);
  const [answered, setAnswered] = useState<Record<string, "approved" | "declined">>({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const load = async () => {
    try {
      setError("");
      const list = await api.listApprovals();
      setApprovals(list);
    } catch {
      setError("Could not load pending approvals.");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleAnswer = async (a: ToolApproval, yes: boolean) => {
    try {
      await api.answerApproval(a.request_id, yes);
      setAnswered((prev) => ({ ...prev, [a.request_id]: yes ? "approved" : "declined" }));
    } catch {
      setError("That choice could not be saved.");
    }
  };

  return (
    <Page
      title="Approvals"
      subtitle="Actions and decisions the assistant is waiting on your confirmation for."
    >
      {error && <p role="alert" className="text-sm font-medium text-danger">{error}</p>}

      {loading ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : approvals.length === 0 ? (
        <PageEmpty
          icon={ShieldCheck}
          title="Nothing needs your approval"
        >
          When an assistant wants to perform an action that needs your confirmation, it appears here.
        </PageEmpty>
      ) : (
        <div className="space-y-3">
          {approvals.map((a) => {
            const toolNameFormatted = (a.tool_name || "Action").replace(/_/g, " ");
            const state = answered[a.request_id];
            return (
              <div
                key={a.request_id}
                className="rounded-xl border border-border bg-card p-4 transition-colors"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div>
                    <h3 className="text-sm font-semibold capitalize text-foreground">
                      {toolNameFormatted}
                    </h3>
                    {a.requested_at && (
                      <p className="mt-0.5 text-2xs text-muted">
                        Requested {new Date(a.requested_at).toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}
                      </p>
                    )}
                  </div>

                  {state ? (
                    <span
                      className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium ${
                        state === "approved"
                          ? "bg-success/15 text-success"
                          : "bg-danger/15 text-danger"
                      }`}
                    >
                      {state === "approved" ? "Approved" : "Declined"}
                    </span>
                  ) : (
                    <div className="flex items-center gap-2">
                      <Button
                        variant="primary"
                        size="md"
                        onClick={() => void handleAnswer(a, true)}
                      >
                        Approve
                      </Button>
                      <Button
                        variant="secondary"
                        size="md"
                        onClick={() => void handleAnswer(a, false)}
                      >
                        Decline
                      </Button>
                    </div>
                  )}
                </div>

                <details className="mt-3 group">
                  <summary className="cursor-pointer text-xs font-medium text-muted hover:text-foreground">
                    View arguments
                  </summary>
                  <pre className="mt-2 max-h-48 overflow-auto rounded-lg border border-border bg-background p-2.5 text-xs font-mono text-muted">
                    {JSON.stringify(a.tool_args, null, 2)}
                  </pre>
                </details>

                {a.thread_id && onOpenThread && (
                  <button
                    type="button"
                    onClick={() => onOpenThread(a.thread_id)}
                    className="mt-3 block text-xs text-accent hover:underline"
                  >
                    Open conversation →
                  </button>
                )}
              </div>
            );
          })}
        </div>
      )}
    </Page>
  );
}
