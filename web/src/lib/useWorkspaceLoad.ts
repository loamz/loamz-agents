import { useCallback, useEffect, useState } from "react";

type Load = (isCurrent: () => boolean) => Promise<void>;

// Late responses belong to the workspace or selection that requested them.
export function useInitialLoad(read: Load) {
  useEffect(() => {
    let current = true;
    void read(() => current);
    return () => {
      current = false;
    };
  }, [read]);
}

// Keep the current detail visible while refreshing it after a save.
export function useWorkspaceLoad(enabled: boolean, read: Load) {
  const [loading, setLoading] = useState(true);
  const initialLoad = useCallback(
    async (isCurrent: () => boolean) => {
      if (!enabled) return;
      try {
        await read(isCurrent);
      } finally {
        if (isCurrent()) setLoading(false);
      }
    },
    [enabled, read],
  );
  useInitialLoad(initialLoad);

  const reload = useCallback(async () => {
    if (!enabled) return;
    setLoading(true);
    try {
      await read(() => true);
    } finally {
      setLoading(false);
    }
  }, [enabled, read]);

  return { loading, reload };
}
