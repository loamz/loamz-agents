import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Link, useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useMemo, useState } from "react";
import { Layers, Plus, Search } from "lucide-react";
import { Button, Dialog, DialogContent, Segmented, toast } from "@/src/design";
import { formatProblem, type AgentView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { TEMPLATES } from "./templates";
import { useDeleteAgent } from "./useDeleteAgent";
import { AgentCard } from "./AgentCard";
import { AgentDetailView } from "./AgentDetailView";

type FilterKind = "all" | "mine" | "published";

export function AgentsWorkspace() {
  const searchParams = useSearchParams();
  const agentId = searchParams.get("id");

  const { agents, loading, load, loadError, open, remove } = useAgentList(agentId);
  const [filter, setFilter] = useState<FilterKind>("all");
  const [query, setQuery] = useState("");
  const [templatesOpen, setTemplatesOpen] = useState(false);

  const filtered = useMemo(() => {
    if (filter === "mine") return agents.filter((agent) => agent.mine);
    if (filter === "published") return agents.filter((agent) => agent.published_version > 0);
    return agents;
  }, [agents, filter]);

  if (agentId) {
    return <AgentDetailView agentId={agentId} />;
  }

  const search = query.trim().toLowerCase();
  const shown = filtered.filter((agent) => {
    return !search || agent.name.toLowerCase().includes(search) || agent.summary.toLowerCase().includes(search);
  });

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <div className="mx-auto w-full max-w-6xl space-y-5 p-6">
        <AgentListHeader onTemplates={() => setTemplatesOpen(true)} />
        <AgentFilters agents={agents} query={query} setQuery={setQuery} filter={filter} setFilter={setFilter} />
        {loadError ? (
          <LoadError message={loadError} retry={load} />
        ) : loading && agents.length === 0 ? (
          <p className="text-sm text-muted">Loading agents…</p>
        ) : shown.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">
              {agents.length === 0 ? "No agents yet" : "No agents match"}
            </p>
            <p className="mt-1 text-xs text-muted">
              Make one with its own instructions, tools and what it may read.
            </p>
          </div>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {shown.map((agent) => (
              <AgentCard key={agent.id} agent={agent} open={open} remove={remove} />
            ))}
          </ul>
        )}
      </div>

      <TemplateDialog open={templatesOpen} onOpenChange={setTemplatesOpen} />
    </div>
  );
}

function AgentListHeader({ onTemplates }: { onTemplates: () => void }) {
  return (
    <header className="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight text-foreground">Agents</h1>
        <p className="mt-1 text-sm text-muted">Assistants with their own instructions, tools and knowledge.</p>
      </div>
      <div className="flex items-center gap-2">
        <Button variant="secondary" size="sm" onClick={onTemplates}>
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
  );
}

function AgentFilters({
  agents,
  query,
  setQuery,
  filter,
  setFilter,
}: {
  agents: AgentView[];
  query: string;
  setQuery: (value: string) => void;
  filter: FilterKind;
  setFilter: (value: FilterKind) => void;
}) {
  return (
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
          { value: "mine", label: `Mine (${agents.filter((agent) => agent.mine).length})` },
          {
            value: "published",
            label: `Published (${agents.filter((agent) => agent.published_version > 0).length})`,
          },
        ]}
      />
    </div>
  );
}

function TemplateDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const router = useRouter();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Start from a template">
        <ul className="grid gap-2 py-2">
          {TEMPLATES.map((template) => (
            <li key={template.id}>
              <button
                type="button"
                onClick={() => router.push(`/agents/new/?template=${template.id}`)}
                className="w-full cursor-pointer rounded-lg border border-border bg-card p-3 text-left transition-colors hover:bg-card-hover"
              >
                <span className="block text-sm font-medium text-foreground">{template.name}</span>
                <span className="block text-xs text-muted">{template.hint}</span>
              </button>
            </li>
          ))}
        </ul>
      </DialogContent>
    </Dialog>
  );
}

function useAgentList(agentId: string | null) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [agents, setAgents] = useState<AgentView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } });
      if (isCurrent()) setAgents(requireData(res, "Could not load agents").items);
    },
    [api, workspace],
  );
  const { loading, reload: load, error: loadError } = useWorkspaceLoad(!!api && !agentId, read);
  const open = async (agent: AgentView) => {
    if (!api) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/sessions", {
      params: { path: { ws: workspace } },
      body: { agent_id: agent.id },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not start a conversation"));
      return;
    }
    router.push(`/chat/?thread=${encodeURIComponent(res.data.id)}`);
  };

  const deleteAgent = useDeleteAgent();
  const remove = async (agent: AgentView) => {
    if (!(await deleteAgent(agent))) return;
    setAgents((all) => all.filter((x) => x.id !== agent.id));
  };

  return { agents, loading, load, loadError, open, remove };
}
