import { confirmAction, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function useDeleteAgent() {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  return async (agent: { id: string; name: string }) => {
    if (!api) return false;
    const ok = await confirmAction({
      title: `Delete ${agent.name}?`,
      description: "This permanently deletes the agent and all its versions.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return false;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/agents/{id}", {
      params: { path: { ws: workspace, id: agent.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete agent"));
      return false;
    }
    return true;
  };
}
