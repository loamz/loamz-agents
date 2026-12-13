import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useState } from "react";
import { type Installed, type Listing } from "@/src/lib/api";
import { useAuth, useAgentsApi } from "@/src/lib/auth";
import { isOffered } from "./installLogic";

export function useCatalog() {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [error, setError] = useState("");
  const [all, setAll] = useState<Listing[]>([]);
  const [categories, setCategories] = useState<string[]>([]);
  const [installed, setInstalled] = useState<Installed[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [catalogRes, installsRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/marketplace", {
          params: { path: { ws: workspace } },
        }),
        api.GET("/api/v1/workspaces/{ws}/me/installs", {
          params: { path: { ws: workspace } },
        }),
      ]);
      if (!isCurrent()) return;

      const catalog = requireData(catalogRes, "Could not load the Marketplace");
      const installs = requireData(installsRes, "Could not load your installed items");
      setAll(catalog.items.filter(isOffered));
      setCategories(catalog.categories);
      setInstalled(installs.items);
      setError("");
    },
    [api, workspace],
  );
  const { loading, error: loadError, reload: refresh } = useWorkspaceLoad(!!api, read);
  const findInstall = useCallback((id: string) => installed.find((i) => i.id === id), [installed]);

  return { all, categories, installed, loading, loadError, error, setError, refresh, findInstall };
}
