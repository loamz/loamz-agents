import { useRouter } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { confirmAction, toast } from "@/src/design";
import { formatProblem, type AgentView, type WorkflowDefinition, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

export function useWorkflow(workflowId: string) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [saving, setSaving] = useState(false);
  const { detail, agents, loading, reload } = useWorkflowData(workflowId);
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
      await reload();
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
    await reload();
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

  return { loading, reload, detail, agents, saving, handleSaveVersion, handlePublish, handleDelete };
}

function useWorkflowData(workflowId: string) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [detail, setDetail] = useState<WorkflowDetail | null>(null);
  const [agents, setAgents] = useState<AgentView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [workflowResponse, agentsResponse] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/workflows/{id}", {
          params: { path: { ws: workspace, id: workflowId } },
        }),
        api.GET("/api/v1/workspaces/{ws}/agents", {
          params: { path: { ws: workspace } },
        }),
      ]);
      if (!isCurrent()) return;
      if (workflowResponse.error || !workflowResponse.data) {
        toast.error(formatProblem(workflowResponse.error, "Could not load workflow"));
        setDetail(null);
        return;
      }
      setDetail(workflowResponse.data);
      if (agentsResponse.data) setAgents(agentsResponse.data.items);
    },
    [api, workspace, workflowId],
  );
  const { loading, reload } = useWorkspaceLoad(!!api, read);
  return { detail, agents, loading, reload };
}
