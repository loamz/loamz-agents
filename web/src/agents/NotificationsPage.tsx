import { Bell } from "lucide-react";
import { useEffect, useState } from "react";
import { Page, PageEmpty } from "../design";
import type { AgentsApi, NotificationItem } from "./api";

function formatTimestamp(val: string | number): string {
  const d = typeof val === "number" ? new Date(val < 1e11 ? val * 1000 : val) : new Date(val);
  if (isNaN(d.getTime())) return "";
  const now = Date.now();
  const diffMinutes = Math.max(0, Math.round((now - d.getTime()) / 60000));
  if (diffMinutes < 1) return "just now";
  if (diffMinutes < 60) return `${diffMinutes}m ago`;
  const diffHours = Math.round(diffMinutes / 60);
  if (diffHours < 24) return `${diffHours}h ago`;
  return d.toLocaleDateString([], { month: "short", day: "numeric" });
}

export function NotificationsPage({
  api,
  onOpenThread,
  onChanged,
}: {
  api: AgentsApi;
  onOpenThread?: (threadId: string) => void;
  onChanged?: () => void;
}) {
  const [items, setItems] = useState<NotificationItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const load = async () => {
    try {
      setError("");
      const list = await api.listNotifications();
      // newest first
      const sorted = [...list].sort((a, b) => {
        const ta = typeof a.created_at === "number" ? a.created_at : new Date(a.created_at).getTime();
        const tb = typeof b.created_at === "number" ? b.created_at : new Date(b.created_at).getTime();
        return tb - ta;
      });
      setItems(sorted);
    } catch {
      setError("Could not load notifications.");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleClick = async (n: NotificationItem) => {
    if (!n.read) {
      try {
        await api.markNotificationRead(n.id);
        setItems((prev) => prev.map((item) => (item.id === n.id ? { ...item, read: true } : item)));
        onChanged?.();
      } catch {
        // Continue even if mark fails
      }
    }
    if (n.thread_id && onOpenThread) {
      onOpenThread(n.thread_id);
    }
  };

  return (
    <Page
      title="Notifications"
      subtitle="Updates on completed tasks, scheduled runs, and assistant alerts."
    >
      {error && <p role="alert" className="text-sm font-medium text-danger">{error}</p>}

      {loading ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : items.length === 0 ? (
        <PageEmpty
          icon={Bell}
          title="You are all caught up"
        >
          Things agents want you to know show up here.
        </PageEmpty>
      ) : (
        <div className="divide-y divide-border rounded-xl border border-border bg-card">
          {items.map((n) => (
            <button
              key={n.id}
              type="button"
              onClick={() => void handleClick(n)}
              className="flex w-full items-start gap-3 p-4 text-left transition-colors hover:bg-card-hover focus-visible:outline-2 focus-visible:outline-accent"
            >
              <div className="mt-1 flex size-2 shrink-0 items-center justify-center">
                {!n.read ? (
                  <span className="size-2 rounded-full bg-accent" aria-label="Unread" />
                ) : (
                  <span className="size-2" />
                )}
              </div>

              <div className="min-w-0 flex-1">
                <div className="flex items-baseline justify-between gap-2">
                  <h3 className={`text-sm ${!n.read ? "font-semibold text-foreground" : "font-medium text-muted"}`}>
                    {n.title}
                  </h3>
                  <span className="shrink-0 text-2xs text-muted">
                    {formatTimestamp(n.created_at)}
                  </span>
                </div>
                {n.body && (
                  <p className="mt-1 text-xs text-muted line-clamp-2">
                    {n.body}
                  </p>
                )}
              </div>
            </button>
          ))}
        </div>
      )}
    </Page>
  );
}
