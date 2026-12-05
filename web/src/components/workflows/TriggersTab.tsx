"use client";

import { Plus, Trash2, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Input, Section, toast } from "@/src/design";
import { formatProblem, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function TriggersTab({ workflow }: { workflow: WorkflowDetail }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [topics, setTopics] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [newTopic, setNewTopic] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/workflows/{id}/triggers", {
          params: { path: { ws: workspace, id: workflow.id } },
        });
        if (!cancelled && res.data) setTopics(res.data.topics);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, workflow.id]);

  const saveTopics = async (next: string[]) => {
    if (!api || !workflow.mine) return;
    setSaving(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/workflows/{id}/triggers", {
        params: { path: { ws: workspace, id: workflow.id } },
        body: { topics: next },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not save triggers"));
        return;
      }
      setTopics(res.data.topics);
      toast.success("Triggers saved");
    } finally {
      setSaving(false);
    }
  };

  const handleAdd = (e: React.FormEvent) => {
    e.preventDefault();
    const t = newTopic.trim();
    if (!t || topics.includes(t)) return;
    setNewTopic("");
    void saveTopics([...topics, t]);
  };

  const handleRemove = (topic: string) => {
    void saveTopics(topics.filter((t) => t !== topic));
  };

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
            <Button type="submit" variant="secondary" disabled={saving || !newTopic.trim() || topics.includes(newTopic.trim())}>
              <Plus />
              <span>Add topic</span>
            </Button>
          </form>
        )}

        {topics.length === 0 ? (
          <p className="text-xs text-muted">No topic triggers configured.</p>
        ) : (
          <ul className="divide-y divide-border rounded-lg border border-border">
            {topics.map((topic) => (
              <li key={topic} className="flex items-center justify-between gap-3 px-3 py-2">
                <div className="flex items-center gap-2">
                  <Zap className="size-4 text-muted" />
                  <span className="font-mono text-xs text-foreground">{topic}</span>
                </div>
                {workflow.mine && (
                  <Button
                    type="button"
                    variant="danger"
                    size="icon-sm"
                    disabled={saving}
                    aria-label={`Remove ${topic}`}
                    onClick={() => handleRemove(topic)}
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
