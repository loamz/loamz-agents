import { useCallback, useState } from "react";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/src/design";
import { formatProblem, type AgentView, type WorkflowView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface CreateWorkflowProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCreated: (workflow: WorkflowView) => void;
}
export function CreateWorkflowDialog(props: CreateWorkflowProps) {
  const { open, onOpenChange } = props;
  const { name, setName, agentId, setAgentId, agents, load, loadError, loadingAgents, busy, handleCreate } =
    useNewWorkflow(props);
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
            {loadError ? (
              <LoadError message={loadError} retry={load} />
            ) : (
              <Select
                value={agentId || agents[0]?.id || ""}
                onValueChange={setAgentId}
                options={agents.map((a) => ({ value: a.id, label: a.name }))}
                placeholder={loadingAgents ? "Loading…" : "No agents yet"}
              />
            )}
            {!loadError && !loadingAgents && agents.length === 0 && (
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
              disabled={busy || loadingAgents || !!loadError || !name.trim() || agents.length === 0}
            >
              {busy ? "Creating…" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function useNewWorkflow({ open, onOpenChange, onCreated }: CreateWorkflowProps) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [name, setName] = useState("");
  const { agentId, setAgentId, agents, load, loadError, loadingAgents } = useFirstAgent(open);
  const [busy, setBusy] = useState(false);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !name.trim()) return;
    if (loadingAgents || loadError) return;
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

  return { name, setName, agentId, setAgentId, agents, load, loadError, loadingAgents, busy, handleCreate };
}

function useFirstAgent(open: boolean) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [agentId, setAgentId] = useState("");
  const [agents, setAgents] = useState<AgentView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } });
      if (isCurrent()) setAgents(requireData(result, "Could not load agents").items);
    },
    [api, workspace],
  );
  const { loading: loadingAgents, error: loadError, reload: load } = useWorkspaceLoad(open && !!api, read);
  return { agentId, setAgentId, agents, load, loadError, loadingAgents };
}
