import { useEffect, useState } from "react";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface AgentInfo {
  id: string;
  name: string;
  /** Files are for the agent's Python, so they are offered where there is some. */
  runsPython: boolean;
}

/** What a conversation shows of the agent it is with; nothing until it is known, or when there is no agent. */
export function useAgentInfo(agentId: string): AgentInfo | null {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [info, setInfo] = useState<AgentInfo | null>(null);

  useEffect(() => {
    if (!api || !agentId) return;
    let cancelled = false;
    void (async () => {
      const { data } = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", {
        params: { path: { ws: workspace, id: agentId } },
      });
      if (!data || cancelled) return;
      const inUse = data.versions.find((v) => v.version === data.published_version) ?? data.versions[0];
      setInfo({ id: agentId, name: data.name, runsPython: Boolean(inUse?.tools.includes("run_python")) });
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, agentId]);

  return info?.id === agentId ? info : null;
}
