"use client";

import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Globe, MoreHorizontal, Play, Plus, ShieldCheck, Trash2, Waypoints } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  Page,
  PageEmpty,
  Section,
  Select,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  Textarea,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import {
  formatProblem,
  formatTime,
  type AgentView,
  type WorkflowDefinition,
  type WorkflowDetail,
  type WorkflowView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { DataAccessPanel } from "./DataAccessPanel";
import { RunsTab } from "./RunsTab";
import { TriggersTab } from "./TriggersTab";
import { VersionsTab } from "./VersionsTab";
import { WorkflowEditor } from "./WorkflowEditor";

type DetailTab = "steps" | "runs" | "triggers" | "versions";

function WorkflowDetailView({ workflowId }: { workflowId: string }) {
  const router = useRouter();
  const searchParams = useSearchParams();
  const tabParam = searchParams.get("tab") as DetailTab | null;
  const runParam = searchParams.get("run");

  const { workspace, serverMe, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const tab: DetailTab =
    tabParam && ["steps", "runs", "triggers", "versions"].includes(tabParam) ? tabParam : "steps";
  const setTab = (next: DetailTab) => {
    router.replace(`/workflows?id=${encodeURIComponent(workflowId)}&tab=${next}`);
  };
  const [detail, setDetail] = useState<WorkflowDetail | null>(null);
  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  const [runOpen, setRunOpen] = useState(false);
  const [runInputJson, setRunInputJson] = useState('{\n  "task": ""\n}');
  const [startingRun, setStartingRun] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const [wRes, aRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/workflows/{id}", {
          params: { path: { ws: workspace, id: workflowId } },
        }),
        api.GET("/api/v1/workspaces/{ws}/agents", {
          params: { path: { ws: workspace } },
        }),
      ]);
      if (wRes.error || !wRes.data) {
        toast.error(formatProblem(wRes.error, "Could not load workflow"));
        setDetail(null);
        return;
      }
      setDetail(wRes.data);
      if (aRes.data) setAgents(aRes.data.items);
    } finally {
      setLoading(false);
    }
  }, [api, workspace, workflowId]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const [wRes, aRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/workflows/{id}", {
            params: { path: { ws: workspace, id: workflowId } },
          }),
          api.GET("/api/v1/workspaces/{ws}/agents", {
            params: { path: { ws: workspace } },
          }),
        ]);
        if (cancelled) return;
        if (wRes.error || !wRes.data) {
          toast.error(formatProblem(wRes.error, "Could not load workflow"));
          setDetail(null);
          return;
        }
        setDetail(wRes.data);
        if (aRes.data) setAgents(aRes.data.items);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, workflowId]);

  const agentNames = useMemo(() => Object.fromEntries(agents.map((a) => [a.id, a.name])), [agents]);

  const handleSaveVersion = async (definition: WorkflowDefinition) => {
    if (!api || !detail) return;
    setSaving(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/workflows/{id}", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { definition },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save workflow version"));
        return;
      }
      toast.success(`Saved version v${res.data?.version ?? ""}`);
      await load();
    } finally {
      setSaving(false);
    }
  };

  const handlePublish = async (version: number) => {
    if (!api || !detail) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/workflows/{id}/publish", {
      params: { path: { ws: workspace, id: detail.id } },
      body: { version },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not update publish state"));
      return;
    }
    toast.success(version === 0 ? "Taken back from workspace" : `Published v${version}`);
    await load();
  };

  const handleStartRun = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !detail) return;
    let parsedInput: unknown = {};
    try {
      parsedInput = runInputJson.trim() ? JSON.parse(runInputJson) : {};
    } catch {
      toast.error("Input must be valid JSON");
      return;
    }
    setStartingRun(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflows/{id}/runs", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { input: parsedInput },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not start run"));
        return;
      }
      setRunOpen(false);
      router.push(
        `/workflows?id=${encodeURIComponent(detail.id)}&tab=runs&run=${encodeURIComponent(res.data.id)}`,
      );
    } finally {
      setStartingRun(false);
    }
  };

  const handleDelete = async () => {
    if (!api || !detail) return;
    const ok = await confirmAction({
      title: `Delete “${detail.name}”?`,
      description: "This permanently deletes the workflow and its versions.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/workflows/{id}", {
      params: { path: { ws: workspace, id: detail.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete workflow"));
      return;
    }
    toast.success("Workflow deleted");
    router.replace("/workflows");
  };

  const back = () => router.push("/workflows");

  if (loading && !detail) {
    return (
      <Body>
        <ObjectHeader crumbs={[{ label: "Workflows", onClick: back }]} icon={Waypoints} title="Workflow" />
        <p className="text-sm text-muted">Loading workflow…</p>
      </Body>
    );
  }

  if (!detail) {
    return (
      <Body>
        <ObjectHeader crumbs={[{ label: "Workflows", onClick: back }]} icon={Waypoints} title="Workflow" />
        <PageEmpty
          icon={Waypoints}
          title="Workflow not found"
          action={
            <Button variant="secondary" onClick={back}>
              Back to Workflows
            </Button>
          }
        />
      </Body>
    );
  }

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Workflows", onClick: back }]}
        icon={Waypoints}
        title={detail.name}
        tools={
          detail.published_version > 0 ? (
            <Badge tone="success">Published v{detail.published_version}</Badge>
          ) : (
            <Badge>Draft</Badge>
          )
        }
        actions={
          <>
            {(detail.published_version > 0 || detail.mine) && (
              <Button size="md" variant="primary" onClick={() => setRunOpen(true)}>
                <Play />
                <span>Run</span>
              </Button>
            )}
            {detail.mine && detail.latest_version > detail.published_version && (
              <Button
                size="md"
                variant="secondary"
                onClick={() => void handlePublish(detail.latest_version)}
              >
                <Globe />
                <span>Publish v{detail.latest_version}</span>
              </Button>
            )}
            {detail.mine && (
              <Menu>
                <MenuTrigger asChild>
                  <Button variant="ghost" size="icon" aria-label="More">
                    <MoreHorizontal />
                  </Button>
                </MenuTrigger>
                <MenuContent align="end">
                  {detail.published_version > 0 && (
                    <MenuItem onSelect={() => void handlePublish(0)}>Unpublish</MenuItem>
                  )}
                  <MenuItem onSelect={() => void handleDelete()}>
                    <Trash2 className="mr-2 size-4 text-danger" />
                    <span className="text-danger">Delete</span>
                  </MenuItem>
                </MenuContent>
              </Menu>
            )}
          </>
        }
      />

      <Tabs value={tab} onValueChange={(v) => setTab(v as DetailTab)} className="flex min-h-0 flex-1 flex-col gap-4">
        <TabsList variant="line">
          <TabsTrigger value="steps">Steps</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="triggers">Triggers</TabsTrigger>
          <TabsTrigger value="versions">
            Versions
            {detail.published_version > 0 ? (
              <Badge className="ml-1.5">v{detail.published_version}</Badge>
            ) : null}
          </TabsTrigger>
        </TabsList>

        <TabsContent value="steps" className="space-y-6">
          <WorkflowEditor
            key={`${detail.id}:${detail.latest_version}`}
            readOnly={!detail.mine}
            name={detail.name}
            nameEditable={false}
            initial={detail.definition ?? { steps: [] }}
            submitLabel="Save draft"
            submitting={saving}
            onSubmit={handleSaveVersion}
            onPublish={detail.mine ? () => handlePublish(detail.latest_version) : undefined}
            agents={agents}
          />

          {isWorkspaceAdmin && !standalone && (
            <Section
              title="Tool and data access"
              description="Until a version is approved, its agents answer without tools or knowledge. Once approved, whoever can start the workflow can make its agents read what the workspace identity was granted."
            >
              <div className="space-y-4">
                <div className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <ShieldCheck className="size-4" />
                  <span>Approval status</span>
                </div>
                <DataAccessPanel
                  workflowId={detail.id}
                  version={detail.published_version || detail.latest_version}
                  running
                />
                {detail.published_version > 0 && detail.latest_version > detail.published_version && (
                  <DataAccessPanel workflowId={detail.id} version={detail.latest_version} running={false} />
                )}
              </div>
            </Section>
          )}
        </TabsContent>

        <TabsContent value="runs">
          <RunsTab workflow={detail} agentNames={agentNames} initialRunId={runParam} />
        </TabsContent>

        <TabsContent value="triggers">
          <TriggersTab workflow={detail} />
        </TabsContent>

        <TabsContent value="versions">
          <VersionsTab workflow={detail} agentNames={agentNames} onPublish={handlePublish} />
        </TabsContent>
      </Tabs>

      <Dialog open={runOpen} onOpenChange={setRunOpen}>
        <DialogContent title={`Run ${detail.name}`}>
          <form onSubmit={handleStartRun} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Input (JSON)</label>
              <Textarea
                value={runInputJson}
                onChange={(e) => setRunInputJson(e.target.value)}
                rows={5}
                className="font-mono text-xs"
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setRunOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={startingRun}>
                {startingRun ? "Starting…" : "Run"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Body>
  );
}

function CreateWorkflowDialog({
  open,
  onOpenChange,
  onCreated,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCreated: (w: WorkflowView) => void;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [name, setName] = useState("");
  const [agentId, setAgentId] = useState("");
  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loadingAgents, setLoadingAgents] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open || !api) return;
    let cancelled = false;
    void (async () => {
      setLoadingAgents(true);
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/agents", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) {
          setAgents(res.data.items);
          if (!agentId && res.data.items[0]) {
            setAgentId(res.data.items[0].id);
          }
        }
      } finally {
        if (!cancelled) setLoadingAgents(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [open, api, workspace, agentId]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !name.trim()) return;
    const chosen = agentId || agents[0]?.id || "";
    if (!chosen) return;
    setBusy(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflows", {
        params: { path: { ws: workspace } },
        body: {
          name: name.trim(),
          definition: {
            steps: [
              {
                id: "agent",
                kind: "agent",
                agent_id: chosen,
                prompt: "{{ input.task }}",
                needs: [],
              },
            ],
          },
        },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create workflow"));
        return;
      }
      setName("");
      onOpenChange(false);
      onCreated(res.data);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        title="New workflow"
        description="It starts with one agent step. Add the rest on the next screen."
      >
        <form onSubmit={handleCreate} className="space-y-4">
          <label className="block space-y-1">
            <span className="text-xs font-medium text-foreground">Name</span>
            <Input
              value={name}
              maxLength={80}
              autoFocus
              placeholder="e.g. Weekly report"
              onChange={(e) => setName(e.target.value)}
              required
            />
          </label>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-foreground">First agent</span>
            <Select
              value={agentId || agents[0]?.id || ""}
              onValueChange={setAgentId}
              options={agents.map((a) => ({ value: a.id, label: a.name }))}
              placeholder={loadingAgents ? "Loading…" : "No agents yet"}
            />
            {!loadingAgents && agents.length === 0 && (
              <span className="block text-2xs text-muted">
                Make an agent under Agents first: a step needs one.
              </span>
            )}
          </label>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={busy || !name.trim() || agents.length === 0}
            >
              {busy ? "Creating…" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function WorkflowsWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("id");

  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [workflows, setWorkflows] = useState<WorkflowView[]>([]);
  const [loading, setLoading] = useState(true);
  const [creating, setCreating] = useState(false);

  useEffect(() => {
    if (!api || selectedId) return;
    let cancelled = false;
    void (async () => {
      setLoading(true);
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/workflows", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setWorkflows(res.data.items);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, selectedId]);

  if (selectedId) {
    return <WorkflowDetailView workflowId={selectedId} />;
  }

  const columns: Column<WorkflowView>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (w) => <span className="font-medium text-foreground">{w.name}</span>,
    },
    {
      key: "status",
      header: "State",
      cell: (w) =>
        w.published_version > 0 ? (
          <Badge tone="success">Published</Badge>
        ) : (
          <Badge>Draft</Badge>
        ),
    },
    {
      key: "published",
      header: "Published",
      cell: (w) => (
        <span className="tabular-nums text-muted">
          {w.published_version > 0 ? `v${w.published_version}` : "—"}
        </span>
      ),
    },
    {
      key: "latest",
      header: "Latest",
      cell: (w) => <span className="tabular-nums text-muted">v{w.latest_version}</span>,
    },
    {
      key: "updated",
      header: "Changed",
      cell: (w) => <span className="text-muted">{formatTime(w.updated_ms)}</span>,
    },
  ];

  return (
    <Page
      title="Workflows"
      subtitle="Steps that run in order: an agent does something, a person approves."
      actions={
        <Button variant="primary" onClick={() => setCreating(true)}>
          <Plus />
          <span>New workflow</span>
        </Button>
      }
    >
      {loading && workflows.length === 0 ? (
        <p className="text-sm text-muted">Loading workflows…</p>
      ) : workflows.length === 0 ? (
        <PageEmpty
          icon={Waypoints}
          title="No workflows yet"
          action={
            <Button variant="primary" onClick={() => setCreating(true)}>
              <Plus />
              <span>New workflow</span>
            </Button>
          }
        >
          Make one: pick an agent, then add an approval step after it.
        </PageEmpty>
      ) : (
        <DataTable
          rows={workflows}
          columns={columns}
          rowKey={(w) => w.id}
          onOpen={(w) => router.push(`/workflows?id=${encodeURIComponent(w.id)}`)}
        />
      )}

      <CreateWorkflowDialog
        open={creating}
        onOpenChange={setCreating}
        onCreated={(w) => router.push(`/workflows?id=${encodeURIComponent(w.id)}`)}
      />
    </Page>
  );
}
