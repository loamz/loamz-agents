import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Link } from "@/src/lib/router";
import { Play, Plus, Square, Trash2 } from "lucide-react";
import { useCallback, useState } from "react";
import { Badge, Button, Input, Segmented, SettingGroup, SettingRow, confirmAction, toast } from "@/src/design";
import { formatProblem, type AgentDetail, type SessionView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { usePeople } from "@/src/lib/people";
import { WakesUpWhen } from "./WakesUpWhen";

type Audience = "owner" | "workspace";

const AUDIENCE_LABEL: Record<Audience, string> = {
  owner: "Its owner and the admins",
  workspace: "Everyone in the workspace",
};

/** The always-on agents that run this agent: start one, and see and change what wakes it, who reaches it and whether it is on. */
export function AlwaysOnTab({ agent }: { agent: AgentDetail }) {
  const { workspace, isWorkspaceAdmin, serverMe } = useAuth();
  const { nameOf, byWhom } = usePeople();
  const me = serverMe?.subject;
  const api = useAgentsApi();

  const [running, setRunning] = useState<SessionView[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [audience, setAudience] = useState<Audience>("owner");
  const [busy, setBusy] = useState(false);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/sessions", {
        params: { path: { ws: workspace }, query: { kind: "always_on" } },
      });
      if (isCurrent())
        setRunning(
          requireData(result, "Could not load automations").items.filter(
            (session) => session.agent_id === agent.id,
          ),
        );
    },
    [api, workspace, agent.id],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const selected = running.find((s) => s.id === selectedId) ?? running[0];
  const canManage = Boolean(selected && (selected.always_on?.owner === me || isWorkspaceAdmin));

  const startAgent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !name.trim()) return;
    setBusy(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/sessions", {
        params: { path: { ws: workspace } },
        body: { kind: "always_on", agent_id: agent.id, title: name.trim(), audience },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not start it"));
        return;
      }
      setName("");
      setSelectedId(res.data.id);
      await load();
    } finally {
      setBusy(false);
    }
  };

  const change = async (body: { paused?: boolean; audience?: Audience }) => {
    if (!api || !selected) return;
    const res = await api.PATCH("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws: workspace, id: selected.id } },
      body,
    });
    if (res.error) toast.error(formatProblem(res.error, "Could not change it"));
    await load();
  };

  const setToolAccess = async (allow: boolean) => {
    if (!api || !selected) return;
    const path = { path: { ws: workspace, id: selected.id } };
    const res = allow
      ? await api.PUT("/api/v1/workspaces/{ws}/sessions/{id}/tool-access", {
          params: path,
          body: { version: agent.published_version || agent.latest_version },
        })
      : await api.DELETE("/api/v1/workspaces/{ws}/sessions/{id}/tool-access", { params: path });
    if (res.error) toast.error(formatProblem(res.error, "Could not change its tools"));
    await load();
  };

  const deleteAgent = async () => {
    if (!api || !selected) return;
    const ok = await confirmAction({
      title: `Delete ${selected.title}?`,
      description: "What it said and what wakes it go with it.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws: workspace, id: selected.id } },
    });
    if (res.error) toast.error(formatProblem(res.error, "Could not delete it"));
    setSelectedId(null);
    await load();
  };

  const settings = selected?.always_on;
  if (loading && running.length === 0)
    return (
      <p role="status" className="text-sm text-muted">
        Loading…
      </p>
    );
  if (loadError) return <LoadError message={loadError} retry={load} />;
  return (
    <div className="space-y-6">
      <SettingGroup
        title="Runs by itself"
        description="An always-on agent keeps its own conversation and notes, and works without anyone signed in."
      >
        {running.map((s) => (
          <SettingRow
            key={s.id}
            label={s.title}
            description={`${AUDIENCE_LABEL[s.always_on?.audience ?? "owner"]} · ${nameOf(s.always_on?.owner ?? "") ?? "Another member"}`}
          >
            {s.always_on?.paused && <Badge tone="neutral">Switched off</Badge>}
            <Button
              size="sm"
              variant={s.id === selected?.id ? "secondary" : "ghost"}
              onClick={() => setSelectedId(s.id)}
            >
              Settings
            </Button>
            <Button size="sm" variant="ghost" asChild>
              <Link href={`/chat/?thread=${encodeURIComponent(s.id)}`}>Open</Link>
            </Button>
          </SettingRow>
        ))}
        <form onSubmit={startAgent} className="flex flex-wrap items-center gap-2 px-4 py-3">
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Name, e.g. Stock keeper"
            className="min-w-48 flex-1"
            maxLength={200}
          />
          <Segmented<Audience>
            label="Who may reach it"
            value={audience}
            onChange={setAudience}
            options={[
              { value: "owner", label: "Me and admins" },
              { value: "workspace", label: "Everyone" },
            ]}
          />
          <Button type="submit" variant="secondary" disabled={busy || !name.trim()}>
            <Plus />
            <span>Start</span>
          </Button>
        </form>
      </SettingGroup>

      {selected && settings && (
        <>
          <WakesUpWhen key={selected.id} agentId={selected.id} canManage={canManage} />
          <SettingGroup title={selected.title}>
            <SettingRow
              label="Who may reach it"
              description="They may write to it, read what it says, and let their agents ask it."
            >
              {canManage ? (
                <Segmented<Audience>
                  label="Who may reach it"
                  value={settings.audience}
                  onChange={(value) => void change({ audience: value })}
                  options={[
                    { value: "owner", label: "Me and admins" },
                    { value: "workspace", label: "Everyone" },
                  ]}
                />
              ) : (
                <span className="text-xs text-muted">{AUDIENCE_LABEL[settings.audience]}</span>
              )}
            </SettingRow>
            <SettingRow
              label="Tools"
              description={
                settings.tools_approved_version
                  ? `Version ${settings.tools_approved_version} uses its tools, approved ${byWhom(settings.tools_approved_by ?? "")}.`
                  : "Only its own: wake up later, notes, asking other agents. An admin can allow the rest."
              }
            >
              {isWorkspaceAdmin && (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => void setToolAccess(!settings.tools_approved_version)}
                >
                  {settings.tools_approved_version ? "Take back" : "Allow tools"}
                </Button>
              )}
            </SettingRow>
            {canManage && (
              <SettingRow
                label={settings.paused ? "Switched off" : "Switched on"}
                description="Switched off, nothing wakes it; what comes waits."
              >
                <Button size="sm" variant="secondary" onClick={() => void change({ paused: !settings.paused })}>
                  {settings.paused ? <Play /> : <Square />}
                  <span>{settings.paused ? "Switch on" : "Switch off"}</span>
                </Button>
                <Button
                  size="icon-sm"
                  variant="danger"
                  aria-label={`Delete ${selected.title}`}
                  onClick={() => void deleteAgent()}
                >
                  <Trash2 />
                </Button>
              </SettingRow>
            )}
          </SettingGroup>
        </>
      )}
    </div>
  );
}
