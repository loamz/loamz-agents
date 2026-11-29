"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Bot, Globe, Plus, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Segmented,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import {
  formatProblem,
  type AgentDetail,
  type AgentView,
  type VersionView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { AgentForm, type AgentFormValues } from "./AgentForm";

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

  const columns: Column<AgentView>[] = [
    {
      key: "name",
      header: "Name",
      cell: (a) => (
        <div className="flex items-center gap-2 font-medium text-foreground">
          <Bot className="text-muted" />
          <span>{a.name}</span>
        </div>
      ),
    },
    {
      key: "owner",
      header: "Scope",
      cell: (a) => (
        <div className="flex items-center gap-1.5">
          {a.mine && <Badge>Mine</Badge>}
          {a.published_version > 0 ? (
            <Badge tone="success">Published v{a.published_version}</Badge>
          ) : (
            <Badge>Draft</Badge>
          )}
        </div>
      ),
    },
    {
      key: "latest",
      header: "Latest",
      cell: (a) => <span className="font-mono text-xs text-muted">v{a.latest_version}</span>,
    },
    {
      key: "updated",
      header: "Updated",
      cell: (a) => <span className="text-xs text-muted">{formatTime(a.updated_ms)}</span>,
    },
  ];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      {/* 48px header */}
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex items-center gap-3">
          <h1 className="text-sm font-semibold text-foreground">Agents</h1>
          <Segmented
            label="Filter agents"
            value={filter}
            onChange={(v) => setFilter(v as FilterKind)}
            options={[
              { value: "all", label: `All (${agents.length})` },
              { value: "mine", label: `Mine (${agents.filter((a) => a.mine).length})` },
              {
                value: "published",
                label: `Published (${agents.filter((a) => a.published_version > 0).length})`,
              },
            ]}
          />
        </div>
        <Link href="/agents/new/">
          <Button size="sm">
            <Plus />
            <span>Create agent</span>
          </Button>
        </Link>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        {loading && agents.length === 0 ? (
          <p className="text-sm text-muted">Loading agents…</p>
        ) : filtered.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">No agents found</p>
            <p className="mt-1 text-xs text-muted">
              Create an agent with custom instructions, tools, and catalog access.
            </p>
            <Link href="/agents/new/" className="mt-4 inline-block">
              <Button size="sm">Create agent</Button>
            </Link>
          </div>
        ) : (
          <DataTable
            rows={filtered}
            columns={columns}
            rowKey={(a) => a.id}
            onOpen={(a) => router.push(`/agents/?id=${encodeURIComponent(a.id)}`)}
          />
        )}
      </div>
    </div>
  );
}
