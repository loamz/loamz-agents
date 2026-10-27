import { Check, Plus, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Input, Segmented, toast } from "../../design";
import { Switch } from "../../me/Switch";
import type { Install, Kind, Listing, MarketplaceApi, Permissions } from "./api";
import { Consent } from "./Consent";
import { Detail } from "./Detail";
import { FakeMarketplaceApi, filterCatalog } from "./fakeCatalog";
import { Logo, TrustMark } from "./Logo";
import { RealMarketplaceApi } from "./realApi";

const kindFilters = ["All", "Connector", "Skill", "Tool", "Agent"] as const;
const kindLabel: Record<string, string> = { All: "All", Connector: "Connectors", Skill: "Skills", Tool: "Tools", Agent: "Agents" };
const sections: Kind[] = ["Connector", "Skill", "Tool", "Agent"];
const defaults = (item: Listing) => Object.fromEntries(item.permissions.map((p) => [p.group, p.default]));
const PENDING = "market.pending";

function Row({ item, install, onOpen, onAdd }: { item: Listing; install?: Install; onOpen: () => void; onAdd: () => void }) {
  const unavailable = item.kind === "Connector" && !item.configured;
  return (
    <li className="flex items-center gap-3 rounded-xl px-2 py-2 hover:bg-card-hover">
      <button type="button" onClick={onOpen} aria-label={item.name} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
        <Logo item={item} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">{item.name}<TrustMark item={item} /></span>
          <span className="block truncate text-xs text-muted">{item.tagline}</span>
        </span>
      </button>
      {unavailable ? <span className="shrink-0 px-2 text-xs text-muted">Coming soon</span>
        : install ? <span role="img" aria-label={`${item.name} is added`} className="grid size-control-md shrink-0 place-items-center text-muted"><Check size={18} /></span>
        : <Button size="icon" variant="secondary" className="rounded-full" aria-label={`${item.kind === "Connector" ? "Connect" : "Add"} ${item.name}`} onClick={onAdd}><Plus size={18} /></Button>}
    </li>
  );
}

const grid = "grid gap-x-6 sm:grid-cols-2";

export default function Marketplace({ api: supplied }: { api?: MarketplaceApi }) {
  const [api] = useState<MarketplaceApi>(() => supplied ?? (new URLSearchParams(window.location.search).get("demo") === "agents" ? new FakeMarketplaceApi() : new RealMarketplaceApi()));
  const [all, setAll] = useState<Listing[]>([]); const [installed, setInstalled] = useState<Install[]>([]);
  const [tab, setTab] = useState<"discover" | "yours">("discover"); const [text, setText] = useState(""); const [kind, setKind] = useState<(typeof kindFilters)[number]>("All");
  const [selected, setSelected] = useState<Listing | null>(null); const [consent, setConsent] = useState<Listing | null>(null);
  const [permissions, setPermissions] = useState<Permissions>({}); const [error, setError] = useState(""); const [busy, setBusy] = useState(false); const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
    try { const [items, saved] = await Promise.all([api.list({}), api.installs()]); setAll(items); setInstalled(saved); setError(""); }
    catch { setError("We could not load the Marketplace. Please try again."); }
    finally { setLoading(false); }
  }, [api]);
  useEffect(() => { void refresh(); }, [refresh]);

  // Back from a vendor's sign-in page: apply the choices made before leaving, and say how it went.
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const done = params.get("connected"), failed = params.get("connect_failed");
    if (!done && !failed) return;
    window.history.replaceState(window.history.state, "", window.location.pathname);
    void (async () => {
      try {
        if (done) {
          const raw = sessionStorage.getItem(`${PENDING}.${done}`);
          if (raw) await api.setPermissions(done, JSON.parse(raw) as Permissions);
          toast.success("Connected");
        } else toast.error("Could not connect. Nothing was added.");
      } catch { /* the connection itself worked; choices can be changed from Manage */ }
      try { sessionStorage.removeItem(`${PENDING}.${done ?? failed}`); } catch { /* not stored */ }
      void refresh();
    })();
  }, [api, refresh]);

  const find = (id: string) => installed.find((i) => i.id === id);
  const query = text.trim();
  const results = useMemo(() => filterCatalog(all, { text: query, kind, category: "All", sort: "Recommended" }), [all, query, kind]);
  const searching = !!query || kind !== "All";
  const attention = installed.filter((i) => i.connection === "attention").length;
  const perform = async (action: () => Promise<void>) => { setBusy(true); setError(""); try { await action(); await refresh(); } catch (e) { setError(e instanceof Error && e.message ? e.message : "That could not be saved. Please try again."); } finally { setBusy(false); } };
  const openConsent = (item: Listing, current?: Install) => { setPermissions(current ? { ...current.permissions } : defaults(item)); setConsent(item); };
  const startConnect = async (item: Listing) => {
    if (!api.connect) return api.install(item.id, permissions);
    try { sessionStorage.setItem(`${PENDING}.${item.id}`, JSON.stringify(permissions)); } catch { /* choices fall back to the defaults */ }
    const url = await api.connect(item.id);
    if (url) { window.location.assign(url); return; }
    await refresh();
  };
  const confirm = () => consent && perform(async () => {
    const existing = !!find(consent.id);
    if (existing) await api.setPermissions(consent.id, permissions);
    else if (consent.kind === "Connector") await startConnect(consent);
    else await api.install(consent.id, permissions);
    setConsent(null);
  });
  const rows = (items: Listing[]) => <ul className={grid}>{items.map((item) => <Row key={item.id} item={item} install={find(item.id)} onOpen={() => setSelected(item)} onAdd={() => openConsent(item)} />)}</ul>;

  const live = selected ? all.find((i) => i.id === selected.id) ?? selected : null;
  const currentConsent = consent ? all.find((i) => i.id === consent.id) ?? consent : null;
  return (
    <div className="marketplace flex min-h-0 flex-1 flex-col overflow-y-auto px-4 py-5 sm:px-8" aria-label="Marketplace">
      {live ? (
        <Detail item={live} install={find(live.id)} busy={busy} onBack={() => setSelected(null)} onAdd={() => openConsent(live)} onManage={() => openConsent(live, find(live.id))}
          onToggle={() => void perform(() => api.setEnabled(live.id, !find(live.id)?.enabled))} onRemove={() => void perform(async () => { await api.remove(live.id); setSelected(null); })}
          onReconnect={() => void perform(() => startConnect(live))} />
      ) : (
        <div className="mx-auto w-full max-w-4xl">
          <h1 className="text-xl font-semibold max-sm:sr-only">Marketplace</h1>
          <div className="mt-4 flex flex-wrap items-center gap-3">
            <Segmented<"discover" | "yours"> label="Marketplace sections" value={tab} onChange={setTab} options={[{ value: "discover", label: "Discover" }, { value: "yours", label: attention ? `Yours (${attention} need attention)` : "Yours" }]} />
            <label className="relative min-w-0 flex-1 basis-60">
              <Search size={16} aria-hidden className="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted" />
              <Input size="lg" type="search" aria-label="Search Marketplace" placeholder="Search tools, skills, agents and connectors" value={text} onChange={(e) => { setText(e.target.value); setTab("discover"); }} className="rounded-full pl-9" />
            </label>
          </div>
          {tab === "yours" ? (
            <section className="mt-6" aria-label="Yours">
              {installed.length === 0 ? <div className="py-16 text-center"><p>Nothing added yet</p><Button className="mt-3" onClick={() => setTab("discover")}>Explore Marketplace</Button></div> : (
                <ul>{installed.map((state) => { const item = all.find((i) => i.id === state.id); if (!item) return null; return (
                  <li key={item.id} className="flex items-center gap-3 rounded-xl px-2 py-2.5 hover:bg-card-hover">
                    <button type="button" aria-label={`${item.name}, manage`} onClick={() => setSelected(item)} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
                      <Logo item={item} /><span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{item.name}</span>
                      <span className="block truncate text-xs text-muted">{state.connection === "attention" ? "Connection needs attention" : state.enabled ? "On" : "Off"}</span></span>
                    </button>
                    <Switch checked={state.enabled} label={`${state.enabled ? "Turn off" : "Turn on"} ${item.name}`} disabled={busy} onChange={(on) => void perform(() => api.setEnabled(item.id, on))} />
                  </li>); })}</ul>
              )}
            </section>
          ) : (
            <>
              <div role="radiogroup" aria-label="Type" className="mt-4 flex flex-wrap gap-1.5">
                {kindFilters.map((k) => (
                  <button key={k} type="button" role="radio" aria-checked={kind === k} onClick={() => setKind(k)}
                    className={`h-control-sm cursor-pointer rounded-full border px-3 text-xs ${kind === k ? "border-accent bg-accent font-semibold text-accent-foreground" : "border-border/70 bg-transparent text-muted hover:bg-card-hover hover:text-foreground"}`}>{kindLabel[k]}</button>
                ))}
              </div>
              <div className="mt-4">
                {loading ? <p aria-busy="true" className="py-12 text-center text-sm text-muted">Loading…</p>
                : searching ? (results.length === 0 && !error ? (
                  <div className="py-16 text-center"><p>{query ? `No results for “${query}”` : "No results with these filters"}</p><p className="mt-1 text-sm text-muted">Try another search or clear your filters.</p>
                    <Button className="mt-3" onClick={() => { setText(""); setKind("All"); }}>Clear search and filters</Button></div>
                ) : rows(results))
                : <>
                  {installed.length > 0 && (
                    <section className="mb-8" aria-label="Added"><h2 className="mb-2 px-2 text-sm font-semibold">Added</h2>
                      <ul className="flex flex-wrap gap-4 px-2">{installed.map((s) => { const item = all.find((i) => i.id === s.id); return item ? <li key={s.id}><button type="button" aria-label={`${item.name}, added`} onClick={() => setSelected(item)} className="flex w-16 cursor-pointer flex-col items-center gap-1.5 border-0 bg-transparent p-0 text-xs text-muted hover:text-foreground"><Logo item={item} size={44} /><span className="w-full truncate text-center">{item.name}</span></button></li> : null; })}</ul></section>
                  )}
                  {sections.map((k) => { const items = all.filter((i) => i.kind === k).sort((a, b) => Number(b.configured !== false) - Number(a.configured !== false)); return items.length === 0 ? null : (
                    <section key={k} className="mb-8" aria-label={kindLabel[k]}>
                      <div className="mb-1 flex items-center justify-between px-2"><h2 className="text-sm font-semibold">{kindLabel[k]}</h2>{items.length > 6 && <Button variant="ghost" size="sm" onClick={() => setKind(k)}>Show all</Button>}</div>
                      {rows(items.slice(0, 6))}
                    </section>); })}
                </>}
              </div>
            </>
          )}
        </div>
      )}
      {error && <div role="alert" className="mx-auto mt-4 w-full max-w-4xl text-sm text-danger">{error} <Button onClick={() => void refresh()}>Try again</Button></div>}
      <Consent item={currentConsent} permissions={permissions} onChange={setPermissions} existing={!!currentConsent && !!find(currentConsent.id)} busy={busy} onCancel={() => setConsent(null)} onConfirm={() => void confirm()} />
    </div>
  );
}
