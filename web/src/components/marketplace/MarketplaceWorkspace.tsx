"use client";

import { useRouter } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Check, Plus, Search } from "lucide-react";
import { Button, Input, Page, Segmented, Select, toast } from "@/src/design";
import { formatProblem, type Installed, type Listing } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { Consent } from "./Consent";
import { Detail } from "./Detail";
import {
  defaultPermissions,
  inMarketTab,
  isSimpleInstall,
  type MarketTab,
  type PermissionMap,
} from "./installLogic";
import { Logo, TrustMark } from "./Logo";
import { PluginDetail } from "./PluginDetail";
import { Switch } from "./Switch";

type Scope = "discover" | "installed";

const ALL_CATEGORIES = "__all__";

const TABS: { id: MarketTab; label: string }[] = [
  { id: "skills", label: "Skills" },
  { id: "tools", label: "Tools" },
  { id: "connectors", label: "Connectors" },
  { id: "plugins", label: "Plugins" },
  { id: "agents", label: "Agent templates" },
];

const words: Record<MarketTab, { find: string; empty: string; none: string }> = {
  skills: {
    find: "Search skills",
    empty: "You have not added any skills yet.",
    none: "No skills match.",
  },
  tools: {
    find: "Search tools",
    empty: "You have not added any tools yet.",
    none: "No tools match.",
  },
  connectors: {
    find: "Search connectors",
    empty: "You have not added any connectors yet.",
    none: "No connectors match.",
  },
  plugins: {
    find: "Search plugins",
    empty: "You have not added any plugins yet.",
    none: "No plugins match.",
  },
  agents: {
    find: "Search agent templates",
    empty: "Templates open directly in the new agent form.",
    none: "No agent templates match.",
  },
};

// One column that may shrink below its longest line, so a long tagline is cut off instead of widening the page on a phone.
const grid = "grid grid-cols-[minmax(0,1fr)] gap-x-6 sm:grid-cols-2";

function Row({
  item,
  install,
  onOpen,
  onAdd,
}: {
  item: Listing;
  install?: Installed;
  onOpen: () => void;
  onAdd: () => void;
}) {
  return (
    <li className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-card-hover">
      <button
        type="button"
        onClick={onOpen}
        aria-label={item.name}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit"
      >
        <Logo item={item} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">
            {item.name}
            <TrustMark item={item} />
          </span>
          <span className="block truncate text-xs text-muted">{item.tagline}</span>
        </span>
      </button>
      {install ? (
        <span
          role="img"
          aria-label={`${item.name} is added`}
          className="grid size-control-md shrink-0 place-items-center text-muted"
        >
          <Check size={18} />
        </span>
      ) : (
        <Button
          size="icon"
          variant="secondary"
          aria-label={`${item.kind === "connector" ? "Connect" : "Add"} ${item.name}`}
          onClick={onAdd}
        >
          <Plus size={18} />
        </Button>
      )}
    </li>
  );
}

export function MarketplaceWorkspace() {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [all, setAll] = useState<Listing[]>([]);
  const [categories, setCategories] = useState<string[]>([]);
  const [installed, setInstalled] = useState<Installed[]>([]);
  const [tab, setTab] = useState<MarketTab>("skills");
  const [scope, setScope] = useState<Scope>("discover");
  const [text, setText] = useState("");
  const [category, setCategory] = useState<string>(ALL_CATEGORIES);
  const [selected, setSelected] = useState<Listing | null>(null);
  const [consent, setConsent] = useState<Listing | null>(null);
  const [permissions, setPermissions] = useState<PermissionMap>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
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
      if (catalogRes.error || !catalogRes.data) {
        setError(formatProblem(catalogRes.error, "We could not load the Marketplace. Please try again."));
        return;
      }
      if (installsRes.error || !installsRes.data) {
        setError(formatProblem(installsRes.error, "We could not load your installed items. Please try again."));
        return;
      }
      setAll(catalogRes.data.items);
      setCategories(catalogRes.data.categories);
      setInstalled(installsRes.data.items);
      setError("");
    } catch {
      setError("We could not load the Marketplace. Please try again.");
    } finally {
      setLoading(false);
    }
  }, [api, workspace]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const [catalogRes, installsRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/marketplace", {
            params: { path: { ws: workspace } },
          }),
          api.GET("/api/v1/workspaces/{ws}/me/installs", {
            params: { path: { ws: workspace } },
          }),
        ]);
        if (cancelled) return;
        if (catalogRes.error || !catalogRes.data) {
          setError(formatProblem(catalogRes.error, "We could not load the Marketplace. Please try again."));
          return;
        }
        if (installsRes.error || !installsRes.data) {
          setError(formatProblem(installsRes.error, "We could not load your installed items. Please try again."));
          return;
        }
        setAll(catalogRes.data.items);
        setCategories(catalogRes.data.categories);
        setInstalled(installsRes.data.items);
        setError("");
      } catch {
        if (!cancelled) setError("We could not load the Marketplace. Please try again.");
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace]);

  const findInstall = useCallback((id: string) => installed.find((i) => i.id === id), [installed]);

  const query = text.trim().toLowerCase();
  const matches = useCallback(
    (item: Listing) => {
      if (category !== ALL_CATEGORIES && item.category !== category) return false;
      if (!query) return true;
      return [item.name, item.tagline, item.description].some((v) => v.toLowerCase().includes(query));
    },
    [category, query],
  );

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

  /** Adding from a list: an agent template opens the New agent form; a plugin or read-only item installs straight away; anything else asks first. */
  const add = (item: Listing) => {
    if (item.kind === "agent") {
      router.push(`/agents/new?market=${encodeURIComponent(item.id)}`);
      return;
    }
    if ((item.kind === "plugin" && !item.needs) || isSimpleInstall(item)) {
      void perform(async () => {
        await installItem(item, defaultPermissions(item));
        toast.success(
          item.kind === "plugin"
            ? `${item.name} added with its bundled items.`
            : `${item.name} added`,
        );
      });
    } else {
      openConsent(item);
    }
  };

  const open = useCallback(
    (item: Listing) => {
      setError("");
      setSelected(item);
      if (!api) return;
      void (async () => {
        const res = await api.GET("/api/v1/workspaces/{ws}/marketplace/{item}", {
          params: { path: { ws: workspace, item: item.id } },
        });
        if (res.data) {
          const full = res.data;
          setSelected((curr) => (curr?.id === full.id ? full : curr));
        }
      })();
    },
    [api, workspace],
  );

  const live = useMemo(() => {
    if (!selected) return null;
    const fromList = all.find((i) => i.id === selected.id);
    if (!fromList) return selected;
    return selected.instructions ? selected : { ...fromList, ...selected };
  }, [selected, all]);

  const currentConsent = consent ? all.find((i) => i.id === consent.id) ?? consent : null;
  const parts = useMemo(
    () =>
      live?.includes
        ? live.includes.map((id) => all.find((i) => i.id === id)).filter((p): p is Listing => !!p)
        : [],
    [live, all],
  );

  const rows = (items: Listing[]) => (
    <ul className={grid}>
      {items.map((item) => (
        <Row
          key={item.id}
          item={item}
          install={findInstall(item.id)}
          onOpen={() => open(item)}
          onAdd={() => add(item)}
        />
      ))}
    </ul>
  );

  const heading = (title: string, hint?: string) => (
    <div className="mb-1 mt-6 px-2 first:mt-0">
      <h2 className="text-sm font-semibold">{title}</h2>
      {hint && <p className="text-xs text-muted">{hint}</p>}
    </div>
  );

  const pool = useMemo(
    () => all.filter((i) => inMarketTab(i, tab) && matches(i)),
    [all, tab, matches],
  );

  const discover = () => {
    if (loading) {
      return (
        <p aria-busy="true" className="py-12 text-center text-sm text-muted">
          Loading…
        </p>
      );
    }
    if (pool.length === 0) {
      return <p className="py-16 text-center text-sm text-muted">{words[tab].none}</p>;
    }
    if (tab === "connectors") {
      const builtIn = pool.filter((i) => i.kind === "tool");
      const outside = pool.filter((i) => i.kind === "connector");
      const openServices = outside.filter(
        (i) => !i.needs && i.permissions.every((p) => p.group === "read"),
      );
      const apps = outside.filter((i) => !openServices.includes(i));
      return (
        <>
          {builtIn.length > 0 && (
            <>
              {heading("Built in", "What comes with Loamz.")}
              {rows(builtIn)}
            </>
          )}
          {openServices.length > 0 && (
            <>
              {heading("Open services", "No account needed. What you ask is sent to the service.")}
              {rows(openServices)}
            </>
          )}
          {apps.length > 0 && (
            <>
              {heading("Apps", "External services and connectors.")}
              {rows(apps)}
            </>
          )}
        </>
      );
    }
    if (tab === "plugins") {
      return (
        <>
          {heading("Bundles", "Skills and connectors that work together, added in one go.")}
          {rows(pool)}
        </>
      );
    }
    const hint = tab === "agents" ? "Templates from Loamz." : "Skills from Loamz.";
    return (
      <>
        {heading("Built in", hint)}
        {rows(pool)}
      </>
    );
  };

  const installedView = () => {
    const items = installed
      .map((state) => ({ state, item: all.find((i) => i.id === state.id) }))
      .filter(
        (x): x is { state: Installed; item: Listing } =>
          !!x.item && inMarketTab(x.item, tab) && matches(x.item),
      );
    if (items.length === 0) {
      return (
        <div className="py-16 text-center">
          <p className="text-sm text-muted">
            {query || category !== ALL_CATEGORIES ? words[tab].none : words[tab].empty}
          </p>
          <Button className="mt-3" onClick={() => setScope("discover")}>
            Discover {TABS.find((t) => t.id === tab)?.label.toLowerCase()}
          </Button>
        </div>
      );
    }
    return (
      <ul className="space-y-0.5">
        {items.map(({ state, item }) => (
          <li key={item.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-card-hover">
            <button
              type="button"
              aria-label={`${item.name}, manage`}
              onClick={() => open(item)}
              className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit"
            >
              <Logo item={item} />
              <span className="min-w-0 flex-1">
                <span className="block text-sm font-medium text-foreground">{item.name}</span>
                <span className="block truncate text-xs text-muted">{state.enabled ? "On" : "Off"}</span>
              </span>
            </button>
            <Switch
              checked={state.enabled}
              label={`${state.enabled ? "Turn off" : "Turn on"} ${item.name}`}
              disabled={busy}
              onChange={(on) => void perform(() => updateInstall(item.id, { enabled: on }))}
            />
          </li>
        ))}
      </ul>
    );
  };

  const categoryOptions = useMemo(
    () => [
      { value: ALL_CATEGORIES, label: "All categories" },
      ...categories.map((c) => ({ value: c, label: c })),
    ],
    [categories],
  );

  return (
    <>
      {live && live.kind === "plugin" ? (
        <PluginDetail
          item={live}
          parts={parts}
          installs={installed}
          installed={!!findInstall(live.id)}
          busy={busy}
          error={error}
          onBack={() => {
            setSelected(null);
            setError("");
          }}
          onAdd={() => add(live)}
          onRemove={() =>
            void perform(async () => {
              await removeItem(live.id);
              toast.success(`${live.name} removed`);
            })
          }
          onOpen={open}
        />
      ) : live ? (
        <Detail
          item={live}
          install={findInstall(live.id)}
          busy={busy}
          error={error}
          onBack={() => {
            setSelected(null);
            setError("");
          }}
          onAdd={() => (isSimpleInstall(live) ? add(live) : openConsent(live))}
          onManage={() => openConsent(live, findInstall(live.id))}
          onToggle={() =>
            void perform(() =>
              updateInstall(live.id, { enabled: !findInstall(live.id)?.enabled }),
            )
          }
          onRemove={() =>
            void perform(async () => {
              await removeItem(live.id);
              setSelected(null);
              toast.success(`${live.name} removed`);
            })
          }
        />
      ) : (
        <Page title="Marketplace" subtitle="Discover and manage skills, connectors, and plugins.">
          <div className="mx-auto w-full max-w-4xl">
            <div role="tablist" aria-label="Marketplace sections" className="flex flex-wrap items-center gap-2">
              {TABS.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={tab === t.id}
                  onClick={() => setTab(t.id)}
                  className={`h-9 cursor-pointer rounded-md border-0 px-3 text-sm ${
                    tab === t.id
                      ? "bg-card-hover font-medium text-foreground"
                      : "bg-transparent text-muted hover:text-foreground"
                  }`}
                >
                  {t.label}
                </button>
              ))}
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-3">
              <Segmented<Scope>
                label="Discover or installed"
                value={scope}
                onChange={setScope}
                options={[
                  { value: "discover", label: "Discover" },
                  { value: "installed", label: "Installed" },
                ]}
              />
              <label className="relative min-w-0 flex-1 basis-56">
                <Search
                  size={16}
                  aria-hidden
                  className="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted"
                />
                <Input
                  size="md"
                  type="search"
                  aria-label="Search"
                  placeholder={words[tab].find}
                  value={text}
                  onChange={(e) => setText(e.target.value)}
                  className="border-transparent bg-card pl-10"
                />
              </label>
              {categories.length > 0 && (
                <Select
                  value={category}
                  onValueChange={setCategory}
                  options={categoryOptions}
                  aria-label="Category"
                  className="w-44"
                />
              )}
            </div>
            {error && (
              <div role="alert" className="mt-4 flex items-center gap-3 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger">
                <span className="flex-1">{error}</span>
                <Button size="sm" onClick={() => void refresh()}>
                  Try again
                </Button>
              </div>
            )}
            <div className="mt-4">{scope === "installed" ? installedView() : discover()}</div>
          </div>
        </Page>
      )}
      <Consent
        item={currentConsent}
        permissions={permissions}
        onChange={setPermissions}
        existing={!!currentConsent && !!findInstall(currentConsent.id)}
        busy={busy}
        onCancel={() => setConsent(null)}
        onConfirm={() => void confirm()}
      />
    </>
  );
}
