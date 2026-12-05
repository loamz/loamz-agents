"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Bot, Globe, Layers, MessageSquare, Pencil, Plus, Search, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  Segmented,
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
import { AgentForm, type AgentFormValues } from "./AgentForm";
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
    void load();
  }, [load]);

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
          catalogs: values.catalogs,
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
    <div className="flex h-full flex-col overflow-hidden">
      {/* 48px header */}
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex min-w-0 items-center gap-2.5">
          <Link
            href="/agents/"
            aria-label="Back to Agents"
            className="flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
          >
            <ArrowLeft />
          </Link>
          <h1 className="truncate text-sm font-semibold text-foreground">{detail.name}</h1>
          {detail.published_version > 0 ? (
            <Badge tone="success">Published v{detail.published_version}</Badge>
          ) : (
            <Badge>Draft</Badge>
          )}
        </div>
        {detail.mine && (
          <div className="flex items-center gap-2">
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
            <Button size="sm" variant="ghost" onClick={() => void handleDelete()} aria-label="Delete agent">
              <Trash2 className="text-danger" />
            </Button>
          </div>
        )}
      </header>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex-1 overflow-y-auto p-6">
          <div className="mx-auto max-w-2xl">
            {detail.mine ? (
              <AgentForm
                key={`${detail.id}:${latestVersion?.version}`}
                initial={{
                  name: detail.name,
                  instructions: latestVersion?.instructions ?? "",
                  tools: latestVersion?.tools ?? [],
                  catalogs: latestVersion?.catalogs ?? [],
                  knowledge: latestVersion?.knowledge ?? [],
                  skills: latestVersion?.skills ?? [],
                }}
                nameEditable={false}
                submitLabel="Save new version"
                submitting={saving}
                onSubmit={handleSaveVersion}
              />
            ) : (
              <div className="space-y-4 rounded-xl border border-border bg-card p-5">
                <h2 className="text-sm font-semibold text-foreground">Published definition</h2>
                <div className="whitespace-pre-wrap text-sm text-foreground">
                  {latestVersion?.instructions}
                </div>
                <div className="text-xs text-muted">
                  Tools: {latestVersion?.tools.length ? latestVersion.tools.join(", ") : "None"}
                </div>
                <div className="text-xs text-muted">
                  Catalogs: {latestVersion?.catalogs.length ? latestVersion.catalogs.join(", ") : "None (reads no data)"}
                </div>
                <div className="text-xs text-muted">
                  Knowledge: {latestVersion?.knowledge?.length ? latestVersion.knowledge.join(", ") : "None"}
                </div>
                <div className="text-xs text-muted">Skills: {latestVersion?.skills.length ? latestVersion.skills.join(", ") : "None"}</div>
              </div>
            )}
          </div>
        </div>

        {/* Versions rail */}
        <aside className="w-72 shrink-0 overflow-y-auto border-l border-border bg-surface p-4">
          <h2 className="mb-3 text-xs font-semibold uppercase tracking-wide text-muted">
            Versions ({detail.versions.length})
          </h2>
          <ul className="space-y-2">
            {detail.versions.map((v) => {
              const isPublished = v.version === detail.published_version;
              return (
                <li
                  key={v.version}
                  className="rounded-lg border border-border bg-card p-3 text-xs"
                >
                  <div className="flex items-center justify-between gap-2">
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
                  <div className="mt-1 text-2xs text-muted">{formatTime(v.created_ms)}</div>
                  <div className="mt-1.5 flex flex-wrap gap-1.5 text-2xs text-muted">
                    <span>{v.tools.length} tools</span>
                    <span>·</span>
                    <span>{v.catalogs.length} catalogs</span>
                  </div>
                </li>
              );
            })}
          </ul>
        </aside>
      </div>
    </div>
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

  useEffect(() => {
    if (!api || agentId) return;
    let cancelled = false;
    setLoading(true);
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

  const [query, setQuery] = useState("");
  const [templatesOpen, setTemplatesOpen] = useState(false);
  const shown = filtered.filter((a) => {
    const q = query.trim().toLowerCase();
    return !q || a.name.toLowerCase().includes(q) || a.summary.toLowerCase().includes(q);
  });

  const open = async (a: AgentView) => {
    if (!api) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/threads", {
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
