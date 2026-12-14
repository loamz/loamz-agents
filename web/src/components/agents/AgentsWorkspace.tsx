import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useMemo, useState } from "react";
import { Bot, Layers, Plus, Search } from "lucide-react";
import { Button, Page, PageEmpty, Segmented, toast } from "@/src/design";
import { formatProblem, type AgentView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useDeleteAgent } from "./useDeleteAgent";
import { AgentCard } from "./AgentCard";
import { AgentDetailView } from "./AgentDetailView";

type FilterKind = "all" | "mine" | "published";

export function AgentsWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const agentId = searchParams.get("id");

  const { agents, loading, load, loadError, open, remove } = useAgentList(agentId);
  const [filter, setFilter] = useState<FilterKind>("all");
  const [query, setQuery] = useState("");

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
    return (
      !search || agent.name.toLowerCase().includes(search) || agent.summary.toLowerCase().includes(search)
    );
  });

  return (
    <Page
      title="Agents"
      subtitle="Assistants with their own instructions, tools and knowledge."
      actions={
        <>
          <Button onClick={() => router.push("/marketplace?tab=agents")}>
            <Layers /> Templates
          </Button>
          <Button variant="primary" onClick={() => router.push("/agents/new")}>
            <Plus /> New agent
          </Button>
        </>
      }
    >
      <AgentFilters agents={agents} query={query} setQuery={setQuery} filter={filter} setFilter={setFilter} />
      {loadError ? (
        <LoadError message={loadError} retry={load} />
      ) : loading && agents.length === 0 ? (
        <p className="text-sm text-muted">Loading agents…</p>
      ) : shown.length === 0 ? (
        <PageEmpty icon={Bot} title={agents.length === 0 ? "No agents yet" : "No agents match"}>
          Make one with its own instructions, tools and what it may read.
        </PageEmpty>
      ) : (
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(min(20rem,100%),1fr))] gap-3">
          {shown.map((agent) => (
            <AgentCard key={agent.id} agent={agent} open={open} remove={remove} />
          ))}
        </ul>
      )}
    </Page>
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
