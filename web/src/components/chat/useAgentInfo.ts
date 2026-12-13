import { useCallback, useState } from "react";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface AgentInfo {
  id: string;
  name: string;
  /** Files are for the agent's Python, so they are offered where there is some. */
  runsPython: boolean;
}

/** What a conversation shows of the agent it is with; nothing until it is known, or when there is no agent. */
export function useAgentInfo(agentId: string) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [info, setInfo] = useState<AgentInfo | null>(null);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      if (!agentId) return;
      const response = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", {
        params: { path: { ws: workspace, id: agentId } },
      });
      if (!isCurrent()) return;
      const data = requireData(response, "Could not load the agent");
      const inUse = data.versions.find((v) => v.version === data.published_version) ?? data.versions[0];
      setInfo({ id: agentId, name: data.name, runsPython: Boolean(inUse?.tools.includes("run_python")) });
    },
    [api, workspace, agentId],
  );
  const { error, reload } = useWorkspaceLoad(!!api && !!agentId, read);
  return { agent: info?.id === agentId ? info : null, error, reload };
}
