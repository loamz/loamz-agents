import { useCallback, useState } from "react";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Gauge } from "lucide-react";
import { Button, Input, Meter, SettingGroup, SettingRow, toast } from "@/src/design";
import { formatProblem, type BudgetView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

type WindowView = BudgetView["windows"][number];

const NAMES: Record<string, string> = { "5h": "5 hours", week: "7 days", month: "30 days" };

/** The workspace's token limits: one per rolling window, each set or not on its own. A run that would pass any is refused. */
export function BudgetPanel() {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [windows, setWindows] = useState<WindowView[] | null>(null);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/budget", { params: { path: { ws: workspace } } });
      if (isCurrent()) setWindows(requireData(result, "Could not load limits").windows);
    },
    [api, workspace],
  );
  const { error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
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

  if (loadError) return <LoadError message={loadError} retry={load} />;
  if (!windows) return <p className="text-xs text-muted">Loading limits…</p>;
  return (
    <SettingGroup
      title="Token budgets"
      description="Tokens the workspace may use in each rolling window. A run that would pass any limit is refused."
    >
      {windows.map((w) => (
        <WindowLimit
          key={`${w.window}:${w.limit_tokens ?? ""}`}
          view={w}
          onSave={(limit) => save(w.window, limit)}
        />
      ))}
    </SettingGroup>
  );
}

function WindowLimit({
  view,
  onSave,
}: {
  view: WindowView;
  onSave: (limit: number | null) => Promise<boolean>;
}) {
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
    >
      <SettingRow
        label={name}
        description={`Used ${view.used_tokens.toLocaleString()} tokens${limit !== null ? ` of ${limit.toLocaleString()}` : " (no limit)"}`}
      >
        {limit !== null && (
          <Meter icon={Gauge} label={`${name} tokens`} used={view.used_tokens} limit={limit} />
        )}
        <Input
          type="number"
          min={1}
          step={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="Token limit"
          aria-label={`Token limit over ${name}`}
          className="w-36"
        />
        <Button type="submit" size="md" disabled={saving || !valid}>
          Set limit
        </Button>
        {limit !== null && (
          <Button type="button" size="md" variant="secondary" disabled={saving} onClick={() => void run(null)}>
            Clear
          </Button>
        )}
      </SettingRow>
    </form>
  );
}
