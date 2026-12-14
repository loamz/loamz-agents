import { LoadError } from "../LoadError";
import { useCallback, useMemo, useState } from "react";
import { Plus, Search } from "lucide-react";
import { AddConnectionDialog } from "@/src/components/connections/AddConnectionDialog";
import { skillAddress } from "@/src/components/skills/SkillList";
import { NEW_SKILL } from "@/src/components/skills/newSkill";
import { Button, Input, Page, Segmented, Select } from "@/src/design";
import { type Listing } from "@/src/lib/api";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { Consent } from "./Consent";
import { Detail } from "./Detail";
import { inMarketTab, type MarketTab } from "./installLogic";
import { PluginDetail } from "./PluginDetail";
import { type Scope, ALL_CATEGORIES, TABS, words } from "./catalog";
import { useMarketplace, type Marketplace } from "./useMarketplace";
import { DiscoverListings } from "./DiscoverListings";
import { InstalledListings } from "./InstalledListings";

export function MarketplaceWorkspace() {
  const market = useMarketplace();
  // Filters survive a visit to a listing and its consent dialog.
  const filters = useFilters(market);
  if (market.loadError)
    return (
      <Page title="Marketplace">
        <LoadError message={market.loadError} retry={market.refresh} />
      </Page>
    );
  const {
    live,
    currentConsent,
    permissions,
    setPermissions,
    findInstall,
    busy,
    cancelConsent,
    confirm,
    connecting,
  } = market;
  return (
    <>
      {live ? (
        <ListingDetail market={market} live={live} />
      ) : (
        <CatalogPage market={market} filters={filters} />
      )}
      <Consent
        item={currentConsent}
        permissions={permissions}
        onChange={setPermissions}
        existing={!!currentConsent && !!findInstall(currentConsent.id)}
        busy={busy}
        onCancel={cancelConsent}
        onConfirm={() => void confirm()}
      />
      <AddConnectionDialog
        kinds={connecting.addableKinds}
        draft={connecting.adding?.draft}
        open={!!connecting.adding}
        onOpenChange={(open) => !open && connecting.close()}
        onAdded={connecting.connected.reload}
      />
    </>
  );
}
function ListingDetail({ market, live }: { market: Marketplace; live: Listing }) {
  const { parts, isAdded, findInstall, busy, error, back, add, remove, open, openConsent, toggle } = market;
  if (market.detailError)
    return (
      <Page title={live.name} onBack={back}>
        <LoadError message={market.detailError} retry={market.retryDetail} />
      </Page>
    );
  return live.kind === "plugin" ? (
    <PluginDetail
      item={live}
      parts={parts}
      isAdded={isAdded}
      installed={!!findInstall(live.id)}
      busy={busy}
      error={error}
      onBack={back}
      onAdd={() => add(live)}
      onRemove={() => remove(live)}
      onOpen={open}
    />
  ) : (
    <Detail
      item={live}
      install={live.kind === "connector" ? undefined : findInstall(live.id)}
      connected={live.kind === "connector" && isAdded(live)}
      busy={busy}
      error={error}
      onBack={back}
      onAdd={() => add(live)}
      onManage={() => openConsent(live, findInstall(live.id))}
      onToggle={() => toggle(live.id, !findInstall(live.id)?.enabled)}
      onRemove={() => remove(live)}
    />
  );
}
function useFilters({ all, categories }: Marketplace) {
  // In the address, so that a skill's page leads back to the list it came from.
  const params = useSearchParams();
  const router = useRouter();
  const tab = TABS.find((t) => t.id === params.get("tab"))?.id ?? "skills";
  const scope: Scope = params.get("show") === "installed" ? "installed" : "discover";
  const show = (next: { tab: MarketTab; scope: Scope }) =>
    router.replace(`/marketplace?${new URLSearchParams({ tab: next.tab, show: next.scope })}`);
  const setTab = (value: MarketTab) => show({ tab: value, scope });
  const setScope = (value: Scope) => show({ tab, scope: value });
  const [text, setText] = useState("");
  const [category, setCategory] = useState<string>(ALL_CATEGORIES);
  const query = text.trim().toLowerCase();
  const matches = useCallback(
    (item: Listing) => {
      if (category !== ALL_CATEGORIES && item.category !== category) return false;
      if (!query) return true;
      return [item.name, item.tagline, item.description].some((v) => v.toLowerCase().includes(query));
    },
    [category, query],
  );

  const pool = useMemo(() => all.filter((i) => inMarketTab(i, tab) && matches(i)), [all, tab, matches]);

  // Only those with something in this tab, and the chosen one, so that it can be seen and changed.
  const categoryOptions = useMemo(() => {
    const inTab = new Set(all.filter((i) => inMarketTab(i, tab)).map((i) => i.category));
    return [
      { value: ALL_CATEGORIES, label: "All categories" },
      ...categories.filter((c) => inTab.has(c) || c === category).map((c) => ({ value: c, label: c })),
    ];
  }, [all, categories, category, tab]);

  return {
    tab,
    setTab,
    scope,
    setScope,
    text,
    setText,
    category,
    setCategory,
    query,
    matches,
    pool,
    categoryOptions,
  };
}
type Filters = ReturnType<typeof useFilters>;
function CatalogPage({ market, filters }: { market: Marketplace; filters: Filters }) {
  const { error, refresh } = market;
  const { tab, scope, setScope, query, category, matches, pool } = filters;
  return (
    <Page
      title="Marketplace"
      subtitle="Skills, tools and connectors for your agents: ready made, or your own."
      actions={<OwnItem tab={tab} market={market} />}
    >
      <div>
        <MarketTabs filters={filters} />
        <ListingFilters filters={filters} />
        {error && (
          <div
            role="alert"
            className="mt-4 flex items-center gap-3 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger"
          >
            <span className="flex-1">{error}</span>
            <Button size="sm" onClick={() => void refresh()}>
              Try again
            </Button>
          </div>
        )}
        <div className="mt-4">
          {scope === "installed" ? (
            <InstalledListings
              market={market}
              tab={tab}
              query={query}
              filtered={!!query || category !== ALL_CATEGORIES}
              matches={matches}
              onDiscover={() => setScope("discover")}
            />
          ) : (
            <DiscoverListings market={market} tab={tab} pool={pool} />
          )}
        </div>
      </div>
    </Page>
  );
}

/** Adding something of the workspace's own, beside what the catalog has. */
function OwnItem({ tab, market }: { tab: MarketTab; market: Marketplace }) {
  const router = useRouter();
  if (tab === "skills")
    return (
      <Button variant="primary" onClick={() => router.push(skillAddress(NEW_SKILL))}>
        <Plus /> New skill
      </Button>
    );
  if (tab === "connectors" && market.connecting.addableKinds.length > 0)
    return (
      <Button variant="primary" onClick={market.connecting.addOther}>
        <Plus /> Add connector
      </Button>
    );
  return null;
}

function MarketTabs({ filters }: { filters: Filters }) {
  const { tab, setTab } = filters;
  return (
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
  );
}

function ListingFilters({ filters }: { filters: Filters }) {
  const { tab, scope, setScope, text, setText, category, setCategory, categoryOptions } = filters;
  return (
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
      {categoryOptions.length > 1 && !(tab === "connectors" && scope === "installed") && (
        <Select
          value={category}
          onValueChange={setCategory}
          options={categoryOptions}
          aria-label="Category"
          className="w-44"
        />
      )}
    </div>
  );
}
