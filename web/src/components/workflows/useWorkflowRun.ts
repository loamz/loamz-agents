import { useCallback, useEffect, useState } from "react";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import type { RunView } from "@/src/lib/api";
import { useAuth, useAgentsApi } from "@/src/lib/auth";

export function useWorkflowRun(runId: string | null) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [run, setRun] = useState<RunView | null>(null);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api || !runId) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/workflow-runs/{run}", {
        params: { path: { ws: workspace, run: runId } },
      });
      if (isCurrent()) setRun(requireData(res, "Could not load this run"));
    },
    [api, workspace, runId],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api && !!runId, read);
  useEffect(() => {
    if (loading || loadError || run?.state !== "running") return;
    const timer = setTimeout(() => void load(), 2500);
    return () => clearTimeout(timer);
  }, [load, loading, loadError, run?.state]);
  return { run, loading, load, loadError };
}
