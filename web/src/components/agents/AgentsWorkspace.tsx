import { Link, useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Bot, Globe, Layers, MessageSquare, Pencil, Plus, Search, Trash2 } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DetailBlock,
  DetailRow,
  Dialog,
  DialogContent,
  ObjectHeader,
  Section,
  Segmented,
  SettingGroup,
  SettingRow,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  WithRail,
  confirmAction,
  toast,
} from "@/src/design";
import {
  formatProblem,
  type AgentDetail,
  type AgentView,
  type VersionView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { partsCount, partsText } from "./parts";
import { AgentForm, type AgentFormValues } from "./AgentForm";
import { AlwaysOnTab } from "./AlwaysOnTab";
import { TEMPLATES } from "./templates";

type FilterKind = "all" | "mine" | "published";

function formatTime(ms: number): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function AgentDetailView({ agentId }: { agentId: string }) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [detail, setDetail] = useState<AgentDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", {
        params: { path: { ws: workspace, id: agentId } },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not load agent"));
        setDetail(null);
      } else {
        setDetail(res.data);
      }
    } finally {
      setLoading(false);
    }
  }, [api, workspace, agentId]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", {
          params: { path: { ws: workspace, id: agentId } },
        });
        if (cancelled) return;
        if (res.error || !res.data) {
          toast.error(formatProblem(res.error, "Could not load agent"));
          setDetail(null);
        } else {
          setDetail(res.data);
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, agentId]);

  const latestVersion: VersionView | undefined = detail?.versions[0];

  const handleSaveVersion = async (values: AgentFormValues) => {
    if (!api || !detail) return;
    setSaving(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/agents/{id}", {
        params: { path: { ws: workspace, id: detail.id } },
        body: {
          instructions: values.instructions,
          tools: values.tools,
          connections: values.connections,
          knowledge: values.knowledge,
          skills: values.skills,
        },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not save version"));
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
    const res = await api.POST("/api/v1/workspaces/{ws}/agents/{id}/publish", {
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

  const handleDelete = async () => {
    if (!api || !detail) return;
    const ok = await confirmAction({
      title: `Delete ${detail.name}?`,
      description: "This permanently deletes the agent and all its versions.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/agents/{id}", {
      params: { path: { ws: workspace, id: detail.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete agent"));
      return;
    }
    toast.success("Agent deleted");
    router.replace("/agents/");
  };

  if (loading && !detail) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-muted">
        Loading agent…
      </div>
    );
  }

  if (!detail) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-6">
        <p className="text-sm text-muted">Agent not found.</p>
        <Link href="/agents/">
          <Button variant="secondary">Back to Agents</Button>
        </Link>
      </div>
    );
  }

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Agents", onClick: () => router.push("/agents/") }, { label: detail.name }]}
        icon={Bot}
        title={detail.name}
        tools={
          <div className="flex items-center gap-1.5">
            {detail.published_version > 0 ? (
              <Badge tone="success">Published v{detail.published_version}</Badge>
            ) : (
              <Badge>Draft</Badge>
            )}
            {!detail.mine && <Badge>Shared</Badge>}
          </div>
        }
        actions={
          <div className="flex items-center gap-2">
            <Link href="/agents/">
              <Button size="sm" variant="secondary">
                <ArrowLeft />
                <span>Back</span>
              </Button>
            </Link>
            {detail.mine && (
              <>
                {detail.published_version > 0 && (
                  <Button size="sm" variant="secondary" onClick={() => void handlePublish(0)}>
                    Unpublish
                  </Button>
                )}
                {detail.latest_version > detail.published_version && (
                  <Button size="sm" onClick={() => void handlePublish(detail.latest_version)}>
                    <Globe />
                    <span>Publish v{detail.latest_version}</span>
                  </Button>
                )}
                <Button size="sm" variant="danger" onClick={() => void handleDelete()} aria-label="Delete agent">
                  <Trash2 />
                  <span>Delete</span>
                </Button>
              </>
            )}
          </div>
        }
      />

      <WithRail
        rail={
          <>
            <DetailBlock title="Metadata">
              <DetailRow label="Status">
                {detail.published_version > 0 ? `Published v${detail.published_version}` : "Draft"}
              </DetailRow>
              <DetailRow label="Latest">
                <span className="font-mono">v{detail.latest_version}</span>
              </DetailRow>
              <DetailRow label="Owner">{detail.mine ? "You" : "Shared"}</DetailRow>
              <DetailRow label="Created">{formatTime(detail.created_ms)}</DetailRow>
              <DetailRow label="Updated">{formatTime(detail.updated_ms)}</DetailRow>
              <DetailRow label="Tools">{latestVersion?.tools.length ?? 0}</DetailRow>
              <DetailRow label="Knowledge">{latestVersion?.knowledge?.length ?? 0}</DetailRow>
              <DetailRow label="Data access">{partsCount(latestVersion?.connections)}</DetailRow>
            </DetailBlock>

            <DetailBlock title={`Versions (${detail.versions.length})`}>
              <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
                {detail.versions.map((v) => {
                  const isPublished = v.version === detail.published_version;
                  return (
                    <div key={v.version} className="px-3 py-2.5 text-xs transition-colors hover:bg-card-hover">
                      <div className="flex min-h-control-sm items-center justify-between gap-2">
                        <span className="font-mono font-semibold text-foreground">v{v.version}</span>
                        {isPublished ? (
                          <Badge tone="success">Published</Badge>
                        ) : (
                          detail.mine && (
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => void handlePublish(v.version)}
                            >
                              Publish
                            </Button>
                          )
                        )}
                      </div>
                      <div className="mt-0.5 text-2xs text-muted">{formatTime(v.created_ms)}</div>
                      <div className="mt-1 flex flex-wrap gap-1.5 text-2xs text-muted">
                        <span>{v.tools.length} tools</span>
                        <span aria-hidden>·</span>
                        <span>{partsCount(v.connections)} data sources</span>
                      </div>
                    </div>
                  );
                })}
              </div>
            </DetailBlock>
          </>
        }
      >
        <Tabs defaultValue="definition" className="space-y-4">
          <TabsList variant="line">
            <TabsTrigger value="definition">Definition</TabsTrigger>
            <TabsTrigger value="versions">Versions ({detail.versions.length})</TabsTrigger>
            <TabsTrigger value="always-on">Runs by itself</TabsTrigger>
          </TabsList>

          <TabsContent value="definition">
            {detail.mine ? (
              <AgentForm
                key={`${detail.id}:${latestVersion?.version}`}
                initial={{
                  name: detail.name,
                  instructions: latestVersion?.instructions ?? "",
                  tools: latestVersion?.tools ?? [],
                  connections: latestVersion?.connections ?? {},
                  knowledge: latestVersion?.knowledge ?? [],
                  skills: latestVersion?.skills ?? [],
                }}
                nameEditable={false}
                submitLabel="Save new version"
                submitting={saving}
                onSubmit={handleSaveVersion}
              />
            ) : (
              <div className="space-y-6">
                <Section title="Instructions">
                  <p className="whitespace-pre-wrap text-sm text-foreground">
                    {latestVersion?.instructions || "No instructions."}
                  </p>
                </Section>
                <SettingGroup title="Capabilities & Data access">
                  <SettingRow label="Tools" description="Functions this agent may call.">
                    <span className="text-xs text-muted">
                      {latestVersion?.tools.length ? latestVersion.tools.join(", ") : "None"}
                    </span>
                  </SettingRow>
                  <SettingRow label="Skills" description="Reusable skills attached to this agent.">
                    <span className="text-xs text-muted">
                      {latestVersion?.skills.length ? latestVersion.skills.join(", ") : "None"}
                    </span>
                  </SettingRow>
                  <SettingRow label="Knowledge" description="Collections searched by this agent.">
                    <span className="text-xs text-muted">
                      {latestVersion?.knowledge?.length ? latestVersion.knowledge.join(", ") : "None"}
                    </span>
                  </SettingRow>
                  <SettingRow label="Data access" description="What this agent may read of the connected systems.">
                    <span className="text-xs text-muted">
                      {partsText(latestVersion?.connections) || "None (reads no data)"}
                    </span>
                  </SettingRow>
                </SettingGroup>
              </div>
            )}
          </TabsContent>

          <TabsContent value="versions">
            <SettingGroup title="Version history" description="Every saved snapshot of this agent.">
              {detail.versions.map((v) => {
                const isPublished = v.version === detail.published_version;
                return (
                  <SettingRow
                    key={v.version}
                    label={`v${v.version}`}
                    description={`${formatTime(v.created_ms)} · ${v.tools.length} tools · ${v.knowledge.length} knowledge · ${partsCount(v.connections)} data sources`}
                  >
                    {isPublished ? (
                      <Badge tone="success">Published</Badge>
                    ) : (
                      detail.mine && (
                        <Button size="sm" variant="secondary" onClick={() => void handlePublish(v.version)}>
                          Publish
                        </Button>
                      )
                    )}
                  </SettingRow>
                );
              })}
            </SettingGroup>
          </TabsContent>

          <TabsContent value="always-on">
            <AlwaysOnTab agent={detail} />
          </TabsContent>
        </Tabs>
      </WithRail>
    </Body>
  );
}

export function AgentsWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const agentId = searchParams.get("id");

  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<FilterKind>("all");
  const [query, setQuery] = useState("");
  const [templatesOpen, setTemplatesOpen] = useState(false);

  useEffect(() => {
    if (!api || agentId) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/agents", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) {
          setAgents(res.data.items);
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, agentId]);

  const filtered = useMemo(() => {
    if (filter === "mine") return agents.filter((a) => a.mine);
    if (filter === "published") return agents.filter((a) => a.published_version > 0);
    return agents;
  }, [agents, filter]);

  if (agentId) {
    return <AgentDetailView agentId={agentId} />;
  }

  const shown = filtered.filter((a) => {
    const q = query.trim().toLowerCase();
    return !q || a.name.toLowerCase().includes(q) || a.summary.toLowerCase().includes(q);
  });

  const open = async (a: AgentView) => {
    if (!api) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/sessions", {
      params: { path: { ws: workspace } },
      body: { agent_id: a.id },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not start a conversation"));
      return;
    }
    router.push(`/chat/?thread=${encodeURIComponent(res.data.id)}`);
  };

  const remove = async (a: AgentView) => {
    if (!api) return;
    const ok = await confirmAction({
      title: `Delete ${a.name}?`,
      description: "This permanently deletes the agent and all its versions.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/agents/{id}", {
      params: { path: { ws: workspace, id: a.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete agent"));
      return;
    }
    setAgents((all) => all.filter((x) => x.id !== a.id));
  };

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <div className="mx-auto w-full max-w-6xl space-y-5 p-6">
        <header className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h1 className="text-2xl font-semibold tracking-tight text-foreground">Agents</h1>
            <p className="mt-1 text-sm text-muted">Assistants with their own instructions, tools and knowledge.</p>
          </div>
          <div className="flex items-center gap-2">
            <Button variant="secondary" size="sm" onClick={() => setTemplatesOpen(true)}>
              <Layers />
              <span>From template</span>
            </Button>
            <Link href="/agents/new/">
              <Button size="sm" className="bg-accent-2 text-accent-2-foreground hover:bg-accent-2-hover">
                <Plus />
                <span>Blank</span>
              </Button>
            </Link>
          </div>
        </header>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex h-control-lg min-w-0 flex-1 items-center gap-2 rounded-lg border border-border bg-card px-3 text-sm text-muted sm:max-w-sm">
            <Search className="size-4 shrink-0" />
            <input
              aria-label="Search agents"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search agents by name or role…"
              className="min-w-0 flex-1 bg-transparent text-foreground outline-none placeholder:text-muted"
            />
          </div>
          <Segmented
            label="Filter agents"
            value={filter}
            onChange={(v) => setFilter(v as FilterKind)}
            options={[
              { value: "all", label: `All (${agents.length})` },
              { value: "mine", label: `Mine (${agents.filter((a) => a.mine).length})` },
              { value: "published", label: `Published (${agents.filter((a) => a.published_version > 0).length})` },
            ]}
          />
        </div>

        {loading && agents.length === 0 ? (
          <p className="text-sm text-muted">Loading agents…</p>
        ) : shown.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">{agents.length === 0 ? "No agents yet" : "No agents match"}</p>
            <p className="mt-1 text-xs text-muted">Make one with its own instructions, tools and what it may read.</p>
          </div>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {shown.map((a) => (
              <li key={a.id} className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4">
                <div className="flex items-start gap-3">
                  <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-badge text-sm font-semibold text-foreground">
                    {a.name.trim().charAt(0).toUpperCase() || "A"}
                  </span>
                  <div className="min-w-0">
                    <h2 className="truncate text-sm font-semibold text-foreground">{a.name}</h2>
                    <p className="line-clamp-2 min-h-8 text-xs leading-4 text-muted">{a.summary || "No instructions yet."}</p>
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 text-2xs text-muted">
                  {a.published_version > 0 ? <Badge tone="success">Published v{a.published_version}</Badge> : <Badge>Draft</Badge>}
                  {!a.mine && <Badge>Shared</Badge>}
                  <span>v{a.latest_version}</span>
                  <span aria-hidden>·</span>
                  <span>{formatTime(a.updated_ms)}</span>
                </div>
                <div className="mt-auto flex items-center justify-between border-t border-border pt-3">
                  <Button size="sm" variant="secondary" onClick={() => void open(a)}>
                    <MessageSquare />
                    <span>Open</span>
                  </Button>
                  <div className="flex items-center gap-1">
                    <Button size="sm" variant="ghost" onClick={() => router.push(`/agents/?id=${encodeURIComponent(a.id)}`)}>
                      <Pencil />
                      <span>{a.mine ? "Edit" : "View"}</span>
                    </Button>
                    {a.mine && (
                      <Button size="sm" variant="ghost" className="text-danger" onClick={() => void remove(a)}>
                        <Trash2 />
                        <span>Delete</span>
                      </Button>
                    )}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      <Dialog open={templatesOpen} onOpenChange={setTemplatesOpen}>
        <DialogContent title="Start from a template">
          <ul className="grid gap-2 py-2">
            {TEMPLATES.map((t) => (
              <li key={t.id}>
                <button
                  type="button"
                  onClick={() => router.push(`/agents/new/?template=${t.id}`)}
                  className="w-full cursor-pointer rounded-lg border border-border bg-card p-3 text-left transition-colors hover:bg-card-hover"
                >
                  <span className="block text-sm font-medium text-foreground">{t.name}</span>
                  <span className="block text-xs text-muted">{t.hint}</span>
                </button>
              </li>
            ))}
          </ul>
        </DialogContent>
      </Dialog>
    </div>
  );
}
