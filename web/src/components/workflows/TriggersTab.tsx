import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Plus, Trash2, Zap } from "lucide-react";
import { useCallback, useState } from "react";
import { Button, Input, Section, toast } from "@/src/design";
import { formatProblem, type TriggerView, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function TriggersTab({ workflow }: { workflow: WorkflowDetail }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [triggers, setTriggers] = useState<TriggerView[]>([]);
  const [newTopic, setNewTopic] = useState("");
  const [saving, setSaving] = useState(false);
  const topics = triggers.map((t) => t.topic ?? "");

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/triggers", {
        params: { path: { ws: workspace }, query: { workflow_id: workflow.id } },
      });
      if (isCurrent()) setTriggers(requireData(result, "Could not load triggers").items);
    },
    [api, workspace, workflow.id],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const addTopic = async (topic: string) => {
    if (!api || !workflow.mine) return;
    setSaving(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/triggers", {
        params: { path: { ws: workspace } },
        body: { workflow_id: workflow.id, topic },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save triggers"));
        return;
      }
      toast.success("Triggers saved");
      await load();
    } finally {
      setSaving(false);
    }
  };

  const removeTrigger = async (trigger: TriggerView) => {
    if (!api || !workflow.mine) return;
    setSaving(true);
    try {
      const res = await api.DELETE("/api/v1/workspaces/{ws}/triggers/{id}", {
        params: { path: { ws: workspace, id: trigger.id } },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save triggers"));
        return;
      }
      toast.success("Triggers saved");
      await load();
    } finally {
      setSaving(false);
    }
  };

  const handleAdd = (e: React.FormEvent) => {
    e.preventDefault();
    const t = newTopic.trim();
    if (!t || topics.includes(t)) return;
    setNewTopic("");
    void addTopic(t);
  };

  if (loadError) return <LoadError message={loadError} retry={load} />;
  if (loading) {
    return <p className="text-sm text-muted">Loading triggers…</p>;
  }

  return (
    <Section
      title="Topic triggers"
      description="Topics whose published messages automatically start a run of this workflow."
    >
      <div className="space-y-4">
        {workflow.mine && (
          <form onSubmit={handleAdd} className="flex items-center gap-2">
            <Input
              value={newTopic}
              onChange={(e) => setNewTopic(e.target.value)}
              placeholder="e.g. orders.created"
              className="max-w-sm font-mono"
              disabled={saving}
            />
            <Button
              type="submit"
              variant="secondary"
              disabled={saving || !newTopic.trim() || topics.includes(newTopic.trim())}
            >
              <Plus />
              <span>Add topic</span>
            </Button>
          </form>
        )}

        {topics.length === 0 ? (
          <p className="text-xs text-muted">No topic triggers configured.</p>
        ) : (
          <ul className="divide-y divide-border rounded-lg border border-border">
            {triggers.map((trigger) => (
              <li key={trigger.id} className="flex items-center justify-between gap-3 px-3 py-2">
                <div className="flex items-center gap-2">
                  <Zap className="size-4 text-muted" />
                  <span className="font-mono text-xs text-foreground">{trigger.topic}</span>
                </div>
                {workflow.mine && (
                  <Button
                    type="button"
                    variant="danger"
                    size="icon-sm"
                    disabled={saving}
                    aria-label={`Remove ${trigger.topic}`}
                    onClick={() => void removeTrigger(trigger)}
                  >
                    <Trash2 />
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </Section>
  );
}
