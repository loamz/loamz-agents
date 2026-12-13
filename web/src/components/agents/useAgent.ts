import { useRouter } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem, type AgentDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { type AgentFormValues } from "./AgentForm";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

import { useDeleteAgent } from "./useDeleteAgent";

export function useAgent(agentId: string) {
  const deleteAgent = useDeleteAgent();
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [saving, setSaving] = useState(false);

  const { detail, loading, reload } = useAgentData(agentId);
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
      await reload();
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
    await reload();
  };

  const handleDelete = async () => {
    if (!api || !detail) return;
    if (!(await deleteAgent(detail))) return;
    toast.success("Agent deleted");
    router.replace("/agents/");
  };

  return { loading, reload, detail, saving, handleSaveVersion, handlePublish, handleDelete };
}

function useAgentData(agentId: string) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [detail, setDetail] = useState<AgentDetail | null>(null);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", {
        params: { path: { ws: workspace, id: agentId } },
      });
      if (!isCurrent()) return;
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not load agent"));
        setDetail(null);
      } else {
        setDetail(res.data);
      }
    },
    [api, workspace, agentId],
  );
  const { loading, reload } = useWorkspaceLoad(!!api, read);
  return { detail, loading, reload };
}
