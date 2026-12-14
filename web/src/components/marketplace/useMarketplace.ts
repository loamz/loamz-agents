import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter } from "@/src/lib/router";
import { useCallback, useMemo, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem, type Installed, type Listing } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { defaultPermissions, isSimpleInstall, type PermissionMap } from "./installLogic";

import { useCatalog } from "./useCatalog";
import { useConnect } from "./useConnect";

export function useMarketplace() {
  const router = useRouter();
  const catalog = useCatalog();

  const { open, back, live, parts, setSelected, detailError, retryDetail } = useSelection(catalog);
  const { busy, perform } = useInstallAction(catalog);
  const { installItem, updateInstall, removeItem } = useInstalls();
  const consent = useInstallConsent(catalog, perform);
  const connecting = useConnect();
  // Agent templates open a draft, and connectors are made for the workspace. Only installs that need permissions ask for consent.
  const add = (item: Listing) => {
    if (item.kind === "connector") {
      connecting.connect(item);
      return;
    }
    if (item.kind === "agent") {
      router.push(`/agents/new?market=${encodeURIComponent(item.id)}`);
      return;
    }
    if ((item.kind === "plugin" && !item.needs) || isSimpleInstall(item)) {
      void perform(async () => {
        await installItem(item, defaultPermissions(item));
        toast.success(
          item.kind === "plugin" ? `${item.name} added with its bundled items.` : `${item.name} added`,
        );
      });
    } else {
      consent.openConsent(item);
    }
  };

  const remove = (item: Listing) =>
    void perform(async () => {
      await removeItem(item.id);
      if (item.kind !== "plugin") setSelected(null);
      toast.success(`${item.name} removed`);
    });
  const toggle = (id: string, enabled: boolean) => void perform(() => updateInstall(id, { enabled }));
  const isAdded = (item: Listing) =>
    item.kind === "connector" ? connecting.has(item) : !!catalog.findInstall(item.id);
  return {
    ...catalog,
    connecting,
    isAdded,
    detailError,
    retryDetail,
    busy,
    add,
    open,
    back,
    remove,
    toggle,
    live,
    parts,
    ...consent,
  };
}
export type Marketplace = ReturnType<typeof useMarketplace>;

function useSelection({ all, setError }: ReturnType<typeof useCatalog>) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [selected, setSelected] = useState<Listing | null>(null);
  const open = useCallback(
    (item: Listing) => {
      setError("");
      setSelected(item);
    },
    [setError],
  );
  const selectedId = selected?.id;
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      if (!selectedId) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/marketplace/{item}", {
        params: { path: { ws: workspace, item: selectedId } },
      });
      if (isCurrent()) setSelected(requireData(res, "Could not load this listing"));
    },
    [api, workspace, selectedId],
  );
  const { error: detailError, reload: retryDetail } = useWorkspaceLoad(!!api && !!selectedId, read);
  const live = useMemo(() => {
    if (!selected) return null;
    const fromList = all.find((i) => i.id === selected.id);
    if (!fromList) return selected;
    return selected.instructions ? selected : { ...fromList, ...selected };
  }, [selected, all]);

  const parts = useMemo(
    () =>
      live?.includes
        ? live.includes.map((id) => all.find((i) => i.id === id)).filter((p): p is Listing => !!p)
        : [],
    [live, all],
  );

  const back = () => {
    setSelected(null);
    setError("");
  };
  return { open, live, parts, back, detailError, retryDetail, setSelected };
}

function useInstalls() {
  const api = useAgentsApi();
  const { workspace } = useAuth();
  const installItem = async (item: Listing, perms: PermissionMap) => {
    if (!api) return;
    const res = await api.PUT("/api/v1/workspaces/{ws}/me/installs/{item}", {
      params: { path: { ws: workspace, item: item.id } },
      body: { permissions: perms },
    });
    if (res.error) {
      throw new Error(formatProblem(res.error, `Could not add ${item.name}.`));
    }
  };

  const updateInstall = async (
    itemId: string,
    change: { enabled?: boolean; permissions?: PermissionMap },
  ) => {
    if (!api) return;
    const res = await api.PATCH("/api/v1/workspaces/{ws}/me/installs/{item}", {
      params: { path: { ws: workspace, item: itemId } },
      body: change,
    });
    if (res.error) {
      throw new Error(formatProblem(res.error, "Could not update item."));
    }
  };

  const removeItem = async (itemId: string) => {
    if (!api) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/me/installs/{item}", {
      params: { path: { ws: workspace, item: itemId } },
    });
    if (res.error) {
      throw new Error(formatProblem(res.error, "Could not remove item."));
    }
  };

  return { installItem, updateInstall, removeItem };
}

function useInstallAction({ refresh, setError }: ReturnType<typeof useCatalog>) {
  const [busy, setBusy] = useState(false);
  const perform = async (action: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await action();
      await refresh();
    } catch (e) {
      const msg = e instanceof Error && e.message ? e.message : "That did not work. Try again.";
      setError(msg);
      toast.error(msg);
    } finally {
      setBusy(false);
    }
  };

  return { busy, perform };
}

function useInstallConsent(
  { all, setError, findInstall }: ReturnType<typeof useCatalog>,
  perform: ReturnType<typeof useInstallAction>["perform"],
) {
  const { installItem, updateInstall } = useInstalls();
  const [consent, setConsent] = useState<Listing | null>(null);
  const [permissions, setPermissions] = useState<PermissionMap>({});
  const openConsent = (item: Listing, current?: Installed) => {
    setError("");
    setPermissions(current ? { ...current.permissions } : defaultPermissions(item));
    setConsent(item);
  };

  const confirm = () =>
    consent &&
    perform(async () => {
      const existing = !!findInstall(consent.id);
      if (existing) {
        await updateInstall(consent.id, { permissions });
        toast.success(`Updated ${consent.name}`);
      } else {
        await installItem(consent, permissions);
        toast.success(`${consent.name} added`);
      }
      setConsent(null);
    });

  const currentConsent = consent ? (all.find((i) => i.id === consent.id) ?? consent) : null;
  return {
    openConsent,
    currentConsent,
    permissions,
    setPermissions,
    confirm,
    cancelConsent: () => setConsent(null),
  };
}
