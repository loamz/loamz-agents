"use client";

import { useCallback, useEffect, useState } from "react";
import { Gauge } from "lucide-react";
import { Button, Input, Meter, toast } from "@/src/design";
import { formatProblem, type BudgetView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

type WindowView = BudgetView["windows"][number];

const NAMES: Record<string, string> = { "5h": "5 hours", week: "7 days", month: "30 days" };

/** The workspace's token limits: one per rolling window, each set or not on its own. A run that would pass any is refused. */
export function BudgetPanel() {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [windows, setWindows] = useState<WindowView[] | null>(null);
  const [failed, setFailed] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!api) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/budget", { params: { path: { ws: workspace } } });
    if (res.data) setWindows(res.data.windows);
    setFailed(res.data ? null : formatProblem(res.error, "Could not load the limits"));
  }, [api, workspace]);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async (window: string, limit: number | null) => {
    if (!api) return false;
    const res = await api.PUT("/api/v1/workspaces/{ws}/budget/{window}", {
      params: { path: { ws: workspace, window } },
      body: { limit_tokens: limit },
    });
    if (!res.data) {
      toast.error(formatProblem(res.error, "Could not update the limit"));
      return false;
    }
    setWindows(res.data.windows);
    toast.success(limit === null ? "Limit cleared" : "Limit updated");
    return true;
  };

  if (failed) return <p className="text-xs text-danger">{failed}</p>;
  if (!windows) return <p className="text-xs text-muted">Loading limits…</p>;
  return (
    <div className="space-y-3">
      <p className="text-xs text-muted">
        Tokens the workspace may use in each rolling window. A run that would pass any limit is refused.
      </p>
      {windows.map((w) => (
        <WindowLimit key={`${w.window}:${w.limit_tokens ?? ""}`} view={w} onSave={(limit) => save(w.window, limit)} />
      ))}
    </div>
  );
}

function WindowLimit({ view, onSave }: { view: WindowView; onSave: (limit: number | null) => Promise<boolean> }) {
  const [input, setInput] = useState(view.limit_tokens != null ? String(view.limit_tokens) : "");
  const [saving, setSaving] = useState(false);
  const name = NAMES[view.window] ?? view.window;
  const limit = view.limit_tokens ?? null;
  const parsed = Number(input.trim());
  const valid = input.trim() !== "" && Number.isInteger(parsed) && parsed >= 1;

  const run = async (next: number | null) => {
    setSaving(true);
    try {
      await onSave(next);
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      aria-label={`${name} limit`}
      onSubmit={(e) => {
        e.preventDefault();
        if (valid) void run(parsed);
      }}
      className="space-y-3 rounded-xl border border-border bg-card p-4"
    >
      <div className="flex items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold text-foreground">{name}</h2>
          <p className="text-xs text-muted">
            Used {view.used_tokens.toLocaleString()} tokens
            {limit !== null ? ` of ${limit.toLocaleString()}` : " (no limit)"}
          </p>
        </div>
        {limit !== null && <Meter icon={Gauge} label={`${name} tokens`} used={view.used_tokens} limit={limit} />}
      </div>
      <div className="flex items-center gap-2">
        <Input
          type="number"
          min={1}
          step={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="Token limit"
          aria-label={`Token limit over ${name}`}
          className="max-w-xs"
        />
        <Button type="submit" size="sm" disabled={saving || !valid}>
          Set limit
        </Button>
        {limit !== null && (
          <Button type="button" size="sm" variant="secondary" disabled={saving} onClick={() => void run(null)}>
            Clear
          </Button>
        )}
      </div>
    </form>
  );
}
