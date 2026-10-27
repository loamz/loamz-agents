import { ArrowLeft, Bot, Check, Plug, SlidersHorizontal, Sparkles, Wrench } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Segmented, Select, Tabs, TabsContent, TabsList, TabsTrigger } from "../../design";
import type { Choice, Install, Kind, Listing, MarketplaceApi, Permissions, Query } from "./api";
import { FakeMarketplaceApi, filterCatalog } from "./fakeCatalog";

const kinds = ["All", "Skill", "Tool", "Connector", "Agent"] as const;
const categories = ["All", "Productivity", "Research", "Writing", "Data and files", "Developer", "Calendar and mail", "Media"];
const sorts = ["Recommended", "Most popular", "Trending", "Newest", "A to Z"] as const;
const choices: { value: Choice; label: string }[] = [{ value: "allow", label: "Allow" }, { value: "ask", label: "Ask" }, { value: "block", label: "Block" }];
const options = (values: readonly string[]) => values.map((value) => ({ value, label: value }));
const defaults = (item: Listing) => Object.fromEntries(item.permissions.map((p) => [p.group, p.default]));
const icons = { Skill: Sparkles, Tool: Wrench, Connector: Plug, Agent: Bot };

function Card({ item, install, onOpen, onAdd }: { item: Listing; install?: Install; onOpen: () => void; onAdd: () => void }) {
  const Icon = icons[item.kind]; const unavailable = item.kind === "Connector" && !item.configured;
  return <article className="flex min-h-36 flex-col gap-2 rounded-xl border border-border bg-card p-3">
    <div className="flex items-start gap-3"><div className="grid size-10 shrink-0 place-items-center rounded-lg bg-badge text-muted"><Icon size={20} aria-hidden /></div>
      <div className="min-w-0 flex-1"><button type="button" onClick={onOpen} className="border-0 bg-transparent p-0 text-left text-sm font-medium text-foreground hover:underline">{item.name}</button><p className="mt-1 text-xs text-muted">{item.tagline}</p></div></div>
    <div className="mt-auto flex items-center gap-2 text-xs text-muted"><span>{item.kind}</span>{item.trust === "verified" ? <span title="Published by Loamz"><Check size={13} className="inline" /> Verified</span> : <span>Community</span>}<span className="flex-1" />
      {unavailable ? <span>Coming soon</span> : <Button size="sm" onClick={install ? onOpen : onAdd}>{install ? "Added · Manage" : "Add"}</Button>}</div>
  </article>;
}

export default function Marketplace({ api: supplied }: { api?: MarketplaceApi }) {
  const [api] = useState<MarketplaceApi>(() => supplied ?? new FakeMarketplaceApi());
  const [all, setAll] = useState<Listing[]>([]); const [installed, setInstalled] = useState<Install[]>([]);
  const [tab, setTab] = useState("discover"); const [query, setQuery] = useState<Query>({ text: "", kind: "All", category: "All", sort: "Recommended" });
  const [section, setSection] = useState<"Top" | "Trending" | "New" | null>(null);
  const [selected, setSelected] = useState<Listing | null>(null); const [consent, setConsent] = useState<Listing | null>(null);
  const [permissions, setPermissions] = useState<Permissions>({}); const [filters, setFilters] = useState(false); const [error, setError] = useState(""); const [busy, setBusy] = useState(false);
  const refresh = useCallback(async () => { try { const [items, saved] = await Promise.all([api.list({}), api.installs()]); setAll(items); setInstalled(saved); setError(""); } catch { setError("We could not load the Marketplace. Please try again."); } }, [api]);
  useEffect(() => { void refresh(); }, [refresh]);
  const shown = useMemo(() => filterCatalog(all, query), [all, query]);
  const selectedInstall = installed.find((i) => i.id === selected?.id);
  const attention = installed.filter((i) => i.connection === "attention").length;
  const active = Number(query.kind !== "All") + Number(query.category !== "All") + Number(query.sort !== "Recommended");
  const searchActive = !!query.text?.trim() || active > 0 || section !== null;
  const clear = () => { setQuery({ text: "", kind: "All", category: "All", sort: "Recommended" }); setSection(null); };
  const perform = async (action: () => Promise<void>) => { setBusy(true); setError(""); try { await action(); await refresh(); } catch { setError("That could not be saved. Please try again."); } finally { setBusy(false); } };
  const openConsent = (item: Listing, current?: Install) => { setPermissions(current ? { ...current.permissions } : defaults(item)); setConsent(item); };
  const filterControls = <div className="grid gap-3 text-xs text-muted">
    <label className="grid gap-1">Type<Select aria-label="Type" value={query.kind ?? "All"} options={options(kinds)} onValueChange={(v) => setQuery({ ...query, kind: v as Kind | "All" })} className="focus:border-border-hover focus:ring-0" /></label>
    <label className="grid gap-1">Category<Select aria-label="Category" value={query.category ?? "All"} options={options(categories)} onValueChange={(v) => setQuery({ ...query, category: v })} className="focus:border-border-hover focus:ring-0" /></label>
    <label className="grid gap-1">Sort<Select aria-label="Sort" value={query.sort ?? "Recommended"} options={options(sorts)} onValueChange={(v) => setQuery({ ...query, sort: v as Query["sort"] })} className="focus:border-border-hover focus:ring-0" /></label>
    {active > 0 && <Button onClick={() => setQuery({ ...query, kind: "All", category: "All", sort: "Recommended" })}>Clear filters</Button>}
  </div>;
  const cards = (items: Listing[]) => <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{items.map((item) => <Card key={item.id} item={item} install={installed.find((i) => i.id === item.id)} onOpen={() => setSelected(item)} onAdd={() => openConsent(item)} />)}</div>;
  const unavailable = selected?.kind === "Connector" && !selected.configured;
  return <div className="marketplace flex min-h-0 flex-1 flex-col overflow-y-auto p-4 sm:p-6" aria-label="Marketplace">
    <div className="mx-auto w-full max-w-6xl">
      {selected ? <>
        <Button variant="ghost" onClick={() => setSelected(null)}><ArrowLeft size={16} /> Back</Button>
        <div className="mt-4 flex flex-wrap items-start gap-4"><div className="grid size-10 place-items-center rounded-lg bg-badge"><span aria-hidden>{selected.kind === "Agent" ? "✦" : "◇"}</span></div><div className="min-w-0 flex-1"><h1 className="text-xl font-semibold">{selected.name}</h1><p className="mt-1 text-xs text-muted">{selected.kind} · {selected.publisher} · {selected.trust === "verified" ? "Verified" : "Community"}</p></div>
          {unavailable ? <span className="text-sm text-muted">Coming soon</span> : <Button variant="primary" onClick={() => openConsent(selected, selectedInstall)}>{selectedInstall ? "Manage permissions" : "Add"}</Button>}</div>
        <p className="mt-6 text-sm">{selected.description}</p>{selected.trust === "community" && <p className="mt-3 text-sm text-warning">This is from the community. Review what it can do before adding it.</p>}
        {unavailable && <p className="mt-4 text-sm text-muted">Connecting this account is not available yet.</p>}
        <h2 className="mt-6 text-sm font-semibold">What it can do</h2>{selected.permissions.length ? <ul className="mt-2 grid gap-2">{selected.permissions.map((p) => <li key={p.group} className="flex justify-between gap-3 text-sm"><span>{p.label}</span><span className="text-xs capitalize text-muted">{p.group}</span></li>)}</ul> : <p className="mt-2 text-sm text-muted">No extra permissions needed.</p>}
        <h2 className="mt-6 text-sm font-semibold">Who sees your text</h2><p className="mt-2 text-sm text-muted">{selected.dataSeenBy.join(", ")}</p><p className="mt-4 text-xs text-muted">Version {selected.version}</p>
        {selectedInstall && <div className="mt-6 flex flex-wrap gap-2"><Button onClick={() => void perform(() => api.setEnabled(selected.id, !selectedInstall.enabled))}>{selectedInstall.enabled ? "Turn off" : "Turn on"}</Button><Button variant="danger" onClick={() => void perform(async () => { await api.remove(selected.id); setSelected(null); })}>Remove</Button></div>}
        <h2 className="mt-8 text-sm font-semibold">Related items</h2><div className="mt-3">{cards(all.filter((i) => i.id !== selected.id && i.category === selected.category).slice(0, 3))}</div>
      </> : <>
        <h1 className="text-xl font-semibold max-sm:sr-only">Marketplace</h1><p className="mt-1 text-xs text-muted">Preview: sample data. Adding an item here does not change your assistant.</p><Tabs value={tab} onValueChange={setTab} className="mt-4"><TabsList aria-label="Marketplace sections"><TabsTrigger value="discover">Discover</TabsTrigger><TabsTrigger value="manage">Your tools{attention ? ` (${attention} need attention)` : ""}</TabsTrigger></TabsList><TabsContent value="discover" forceMount className="sr-only">Discover Marketplace</TabsContent><TabsContent value="manage" forceMount className="sr-only">Your tools</TabsContent></Tabs>
        {tab === "manage" ? <div className="mt-6">{installed.length === 0 ? <div className="py-12 text-center"><p>Nothing added yet</p><Button className="mt-3" onClick={() => setTab("discover")}>Explore Marketplace</Button></div> : kinds.slice(1).map((kind) => { const items = all.filter((i) => i.kind === kind && installed.some((v) => v.id === i.id)); return items.length ? <section key={kind} className="mb-6"><h2 className="mb-2 text-sm font-semibold">{kind}s</h2>{items.map((item) => { const state = installed.find((v) => v.id === item.id)!; return <div key={item.id} className="flex items-center gap-3 border-b border-border py-3"><div className="flex-1"><p className="text-sm font-medium">{item.name}</p><p className="text-xs text-muted">{state.connection === "attention" ? "Connection needs attention" : state.enabled ? "On" : "Off"}</p></div><Button role="switch" aria-checked={state.enabled} aria-label={`${state.enabled ? "Turn off" : "Turn on"} ${item.name}`} onClick={() => void perform(() => api.setEnabled(item.id, !state.enabled))}>{state.enabled ? "Turn off" : "Turn on"}</Button><Button onClick={() => setSelected(item)}>Manage</Button></div>; })}</section> : null; })}</div> : <>
          <div className="mt-5 flex gap-2"><Input size="lg" aria-label="Search Marketplace" placeholder="Search tools, skills, agents and connectors" value={query.text} onChange={(e) => { setQuery({ ...query, text: e.target.value }); setSection(null); }} className="focus:border-border-hover focus:ring-0" /><Button className="sm:hidden" size="lg" onClick={() => setFilters(true)}><SlidersHorizontal size={16} /> Filters{active ? ` (${active})` : ""}</Button></div>
          <div className="mt-5 flex gap-6"><aside className="hidden w-40 shrink-0 sm:block">{filterControls}</aside><div className="min-w-0 flex-1">
            {shown.length === 0 && !error ? <div className="py-12 text-center"><p>{query.text?.trim() ? `No results for “${query.text.trim()}”` : "No results with these filters"}</p><p className="mt-1 text-sm text-muted">Try another search or clear your filters.</p>{searchActive && <Button className="mt-3" onClick={clear}>Clear search and filters</Button>}</div>
              : searchActive ? <>{section && <Button variant="ghost" onClick={() => setSection(null)}><ArrowLeft size={16} /> Back</Button>}<h2 className="mb-3 text-sm font-semibold">{section ?? "Results"}</h2>{cards(section === "Trending" ? [...shown].sort((a, b) => b.trending - a.trending) : section === "New" ? [...shown].sort((a, b) => b.addedAt.localeCompare(a.addedAt)) : shown)}</>
              : (["Top", "Trending", "New"] as const).map((name) => { const ordered = name === "Trending" ? [...shown].sort((a, b) => b.trending - a.trending) : name === "New" ? [...shown].sort((a, b) => b.addedAt.localeCompare(a.addedAt)) : shown; return <section key={name} className="mb-7"><div className="mb-3 flex items-center justify-between"><h2 className="text-sm font-semibold">{name}</h2><Button variant="ghost" size="sm" onClick={() => setSection(name)}>Show all</Button></div>{cards(ordered.slice(0, 3))}</section>; })}
          </div></div>
        </>}
      </>}
      {error && <div role="alert" className="mt-4 text-sm text-danger">{error} <Button onClick={() => void refresh()}>Try again</Button></div>}
    </div>
    <Dialog open={filters} onOpenChange={setFilters}><DialogContent title="Filters" className="marketplace-dialog">{filterControls}<DialogFooter><Button variant="primary" onClick={() => setFilters(false)}>Show results</Button></DialogFooter></DialogContent></Dialog>
    <Dialog open={!!consent} onOpenChange={(open) => { if (!open) setConsent(null); }}><DialogContent title={selectedInstall && selected?.id === consent?.id ? `Manage ${consent?.name}` : `Add ${consent?.name}?`} className="marketplace-dialog max-sm:max-h-[100dvh] max-sm:h-[100dvh] max-sm:w-full max-sm:rounded-none">
      {consent && <><p className="text-sm text-muted">Allow: it can do this without asking. Ask each time: it waits for your yes. Block: it cannot do this.</p>{consent.trust === "community" && <p className="mt-3 text-sm text-warning">This is from the community. Review what it can do before adding it.</p>}
        <div className="mt-4 grid gap-4">{consent.permissions.map((p) => <div key={p.group} className="grid gap-2"><div className="flex justify-between gap-2 text-sm"><span>{p.label}</span><span className="text-xs capitalize text-muted">{p.group}</span></div><Segmented<Choice> label={p.label} value={permissions[p.group] ?? p.default} onChange={(value) => setPermissions({ ...permissions, [p.group]: value })} options={choices} className="w-fit" /></div>)}</div>
        <p className="mt-4 text-sm">Who sees your text: {consent.dataSeenBy.join(", ")}</p><DialogFooter className="sticky bottom-0 bg-card py-2"><Button onClick={() => setConsent(null)}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void perform(async () => { const exists = installed.some((i) => i.id === consent.id); if (exists) await api.setPermissions(consent.id, permissions); else await api.install(consent.id, permissions); setConsent(null); })}>{installed.some((i) => i.id === consent.id) ? "Save" : consent.permissions.length > 0 && consent.permissions.every((p) => permissions[p.group] === "block") ? "Add without access" : "Add"}</Button></DialogFooter></>}
    </DialogContent></Dialog>
  </div>;
}
