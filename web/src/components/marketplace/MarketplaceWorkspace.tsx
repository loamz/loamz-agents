import { LoadError } from "../LoadError";
import { useCallback, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { Button, Input, Page, Segmented, Select } from "@/src/design";
import { type Listing } from "@/src/lib/api";
import { Consent } from "./Consent";
import { Detail } from "./Detail";
import { inMarketTab, isSimpleInstall, type MarketTab } from "./installLogic";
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
  const { live, currentConsent, permissions, setPermissions, findInstall, busy, cancelConsent, confirm } =
    market;
  return (
    <>
      {live ? <ListingDetail market={market} live={live} /> : <CatalogPage market={market} filters={filters} />}
      <Consent
        item={currentConsent}
        permissions={permissions}
        onChange={setPermissions}
        existing={!!currentConsent && !!findInstall(currentConsent.id)}
        busy={busy}
        onCancel={cancelConsent}
        onConfirm={() => void confirm()}
      />
    </>
  );
}
function ListingDetail({ market, live }: { market: Marketplace; live: Listing }) {
  const { parts, installed, findInstall, busy, error, back, add, remove, open, openConsent, toggle } = market;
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
      installs={installed}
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
      install={findInstall(live.id)}
      busy={busy}
      error={error}
      onBack={back}
      onAdd={() => (isSimpleInstall(live) ? add(live) : openConsent(live))}
      onManage={() => openConsent(live, findInstall(live.id))}
      onToggle={() => toggle(live.id, !findInstall(live.id)?.enabled)}
      onRemove={() => remove(live)}
    />
  );
}
function useFilters({ all, categories }: Marketplace) {
  const [tab, setTab] = useState<MarketTab>("skills");
  const [scope, setScope] = useState<Scope>("discover");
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

  const categoryOptions = useMemo(
    () => [
      { value: ALL_CATEGORIES, label: "All categories" },
      ...categories.map((c) => ({ value: c, label: c })),
    ],
    [categories],
  );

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
    <Page title="Marketplace" subtitle="Discover and manage skills, connectors, and plugins.">
      <div className="mx-auto w-full max-w-4xl">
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
      {categoryOptions.length > 1 && (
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
