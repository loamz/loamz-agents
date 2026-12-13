import { useCallback, useState } from "react";
import { formatProblem, type Installed, type Listing } from "@/src/lib/api";
import { useAuth, useAgentsApi } from "@/src/lib/auth";
import { useInitialLoad } from "@/src/lib/useWorkspaceLoad";

export function useCatalog() {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [error, setError] = useState("");
  const [all, setAll] = useState<Listing[]>([]);
  const [categories, setCategories] = useState<string[]>([]);
  const [installed, setInstalled] = useState<Installed[]>([]);
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(
    async (isCurrent: () => boolean = () => true) => {
      if (!api) return;
      try {
        const [catalogRes, installsRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/marketplace", {
            params: { path: { ws: workspace } },
          }),
          api.GET("/api/v1/workspaces/{ws}/me/installs", {
            params: { path: { ws: workspace } },
          }),
        ]);
        if (!isCurrent()) return;
        if (catalogRes.error || !catalogRes.data) {
          setError(formatProblem(catalogRes.error, "We could not load the Marketplace. Please try again."));
          return;
        }
        if (installsRes.error || !installsRes.data) {
          setError(
            formatProblem(installsRes.error, "We could not load your installed items. Please try again."),
          );
          return;
        }
        setAll(catalogRes.data.items);
        setCategories(catalogRes.data.categories);
        setInstalled(installsRes.data.items);
        setError("");
      } catch {
        if (isCurrent()) setError("We could not load the Marketplace. Please try again.");
      } finally {
        if (isCurrent()) setLoading(false);
      }
    },
    [api, workspace],
  );

  useInitialLoad(refresh);

  const findInstall = useCallback((id: string) => installed.find((i) => i.id === id), [installed]);

  return { all, categories, installed, loading, error, setError, refresh, findInstall };
}
