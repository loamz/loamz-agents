import { useCallback, useEffect, useRef, useState } from "react";
import { formatProblem } from "./api";

export function requireData<T>(response: { data?: T; error?: unknown }, fallback: string): T {
  if (response.data === undefined || response.data === null)
    throw new Error(formatProblem(response.error, fallback));
  return response.data;
}

type Load = (isCurrent: () => boolean) => Promise<void>;

// A late response must not replace a newer result, even when a manual retry
// overtakes a background refresh. Keep rendered data visible while refreshing.
export function useWorkspaceLoad(enabled: boolean, read: Load, revision = 0) {
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const latest = useRef(0);
  const active = useRef<Load | null>(null);
  const reload = useCallback(async () => {
    if (!enabled || active.current !== read) return;
    const request = ++latest.current;
    const isCurrent = () => request === latest.current && active.current === read;
    setLoading(true);
    setError("");
    try {
      await read(isCurrent);
    } catch (reason) {
      if (isCurrent()) setError(formatProblem(reason, "Could not load this page"));
    } finally {
      if (isCurrent()) setLoading(false);
    }
  }, [enabled, read]);

  useEffect(() => {
    active.current = enabled ? read : null;
    void reload();
    return () => {
      active.current = null;
    };
  }, [enabled, read, reload, revision]);
  return { loading: enabled && loading, error: enabled ? error : "", reload };
}
