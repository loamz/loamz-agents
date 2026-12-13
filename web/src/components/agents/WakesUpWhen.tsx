import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Clock, Plus, Trash2, Zap } from "lucide-react";
import { useCallback, useState } from "react";
import { Button, Input, Segmented, SettingGroup, SettingRow, toast } from "@/src/design";
import { formatProblem, type TriggerView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

type TriggerKind = "schedule" | "topic";

const BROWSER_TIME_ZONE = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";

function describe(trigger: TriggerView): string {
  if (trigger.schedule) return `${trigger.schedule.cron} (${trigger.schedule.zone})`;
  return trigger.topic ?? "";
}

/** What wakes one always-on agent: schedules and topics. Its owner and the admins change them. */
export function WakesUpWhen({ agentId, canManage }: { agentId: string; canManage: boolean }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [triggers, setTriggers] = useState<TriggerView[]>([]);
  const [kind, setKind] = useState<TriggerKind>("schedule");
  const [cron, setCron] = useState("0 9 * * 1-5");
  const [zone, setZone] = useState(BROWSER_TIME_ZONE);
  const [message, setMessage] = useState("");
  const [topic, setTopic] = useState("");
  const [saving, setSaving] = useState(false);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/triggers", {
        params: { path: { ws: workspace }, query: { always_on_agent_id: agentId } },
      });
      if (isCurrent()) setTriggers(requireData(result, "Could not load triggers").items);
    },
    [api, workspace, agentId],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const addTrigger = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api) return;
    const when =
      kind === "schedule" ? { schedule: { cron: cron.trim(), zone: zone.trim() } } : { topic: topic.trim() };
    setSaving(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/triggers", {
        params: { path: { ws: workspace } },
        body: { always_on_agent_id: agentId, message: message.trim(), ...when },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add it"));
        return;
      }
      setMessage("");
      setTopic("");
      await load();
    } finally {
      setSaving(false);
    }
  };

  const removeTrigger = async (trigger: TriggerView) => {
    if (!api) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/triggers/{id}", {
      params: { path: { ws: workspace, id: trigger.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not remove it"));
      return;
    }
    await load();
  };

  if (loading && triggers.length === 0)
    return (
      <p role="status" className="text-sm text-muted">
        Loading…
      </p>
    );
  if (loadError) return <LoadError message={loadError} retry={load} />;
  return (
    <SettingGroup title="Wakes up when" description="Besides a message from someone who may reach it.">
      {triggers.length === 0 && <SettingRow label="Nothing yet" description="It wakes only when written to." />}
      {triggers.map((trigger) => (
        <SettingRow
          key={trigger.id}
          label={trigger.schedule ? "On a schedule" : "On a topic"}
          description={trigger.message ? `${describe(trigger)} · “${trigger.message}”` : describe(trigger)}
        >
          {trigger.schedule ? <Clock className="size-4 text-muted" /> : <Zap className="size-4 text-muted" />}
          {canManage && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Remove ${describe(trigger)}`}
              onClick={() => void removeTrigger(trigger)}
            >
              <Trash2 />
            </Button>
          )}
        </SettingRow>
      ))}
      {canManage && (
        <form onSubmit={addTrigger} className="flex flex-wrap items-center gap-2 px-4 py-3">
          <Segmented<TriggerKind>
            label="Kind of trigger"
            value={kind}
            onChange={setKind}
            options={[
              { value: "schedule", label: "Schedule" },
              { value: "topic", label: "Topic" },
            ]}
          />
          {kind === "schedule" ? (
            <>
              <Input
                value={cron}
                onChange={(e) => setCron(e.target.value)}
                placeholder="0 9 * * 1-5"
                className="w-36 font-mono"
                aria-label="Cron"
              />
              <Input
                value={zone}
                onChange={(e) => setZone(e.target.value)}
                placeholder="Europe/Berlin"
                className="w-40"
                aria-label="Time zone"
              />
              <Input
                value={message}
                onChange={(e) => setMessage(e.target.value)}
                placeholder="What it is told then"
                className="min-w-48 flex-1"
                maxLength={2000}
              />
            </>
          ) : (
            <Input
              value={topic}
              onChange={(e) => setTopic(e.target.value)}
              placeholder="e.g. orders.created"
              className="min-w-48 flex-1 font-mono"
              aria-label="Topic"
            />
          )}
          <Button
            type="submit"
            variant="secondary"
            disabled={saving || (kind === "topic" ? !topic.trim() : !cron.trim())}
          >
            <Plus />
            <span>Add</span>
          </Button>
        </form>
      )}
    </SettingGroup>
  );
}
