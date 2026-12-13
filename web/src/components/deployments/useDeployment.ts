import { useCallback, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";
import type { Deployment, DeploymentApi } from "./api";

export function useDeploymentRead<T>(fetch: () => Promise<T>) {
  const [data, setData] = useState<T>();
  const [error, setError] = useState("");
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      try {
        const result = await fetch();
        if (isCurrent()) {
          setData(result);
          setError("");
        }
      } catch (reason) {
        if (isCurrent()) setError(formatProblem(reason));
      }
    },
    [fetch],
  );
  const { loading, reload } = useWorkspaceLoad(true, read);
  return { data, setData, error, loading, reload };
}

export function useAction() {
  const [busy, setBusy] = useState(false);
  const run = async (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    try {
      await action();
    } catch (error) {
      toast.error(formatProblem(error));
    } finally {
      setBusy(false);
    }
  };
  return { busy, run };
}
export function useDeployment(api: DeploymentApi, id: string) {
  const result = useDeploymentRead(useCallback(() => api.get(id), [api, id]));
  const { run, busy } = useAction();
  const save = (action: () => Promise<Deployment>, message: string) =>
    run(async () => {
      result.setData(await action());
      toast.success(message);
    });
  return { ...result, api, busy, save, run };
}

export type DetailProps = { deployment: Deployment; actions: ReturnType<typeof useDeployment> };
