import { Check, ChevronDown, Pencil, PenLine, Plus, Search, Sparkles, Trash2, Upload } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Input, Menu, MenuContent, MenuItem, MenuTrigger, Segmented, toast } from "../../design";
import { Switch } from "../../me/Switch";
import { isCustom, type CustomDraft, type Install, type Listing, type MarketplaceApi, type Permissions, type Skill } from "./api";
import { AddConnector } from "./AddConnector";
import { Consent } from "./Consent";
import { Detail } from "./Detail";
import { FakeMarketplaceApi } from "./fakeCatalog";
import { IconTile, Logo, TrustMark } from "./Logo";
import { PluginDetail } from "./PluginDetail";
import { RealMarketplaceApi } from "./realApi";
import { SkillForm } from "./SkillForm";
import { UploadSkill } from "./UploadSkill";

type Tab = "skills" | "connectors" | "plugins";
type Scope = "yours" | "discover";
const TABS: { id: Tab; label: string }[] = [{ id: "skills", label: "Skills" }, { id: "connectors", label: "Connectors" }, { id: "plugins", label: "Plugins" }];
const PENDING = "market.pending";
const defaults = (item: Listing) => Object.fromEntries(item.permissions.map((p) => [p.group, p.default]));
/** What can be added with one tap: no sign-in and nothing that changes or deletes anything. */
const simple = (item: Listing) => item.kind !== "Connector" && item.permissions.every((p) => p.group === "read");
const inTab = (item: Listing, tab: Tab) => (tab === "skills" ? item.kind === "Skill" : tab === "connectors" ? item.kind === "Tool" || item.kind === "Connector" : item.kind === "Plugin");
const words: Record<Tab, { find: string; empty: string; none: string }> = {
  skills: { find: "Search skills", empty: "You have not added any skills yet.", none: "No skills match." },
  connectors: { find: "Search connectors", empty: "You have not added any connectors yet.", none: "No connectors match." },
  plugins: { find: "Search plugins", empty: "You have not added any plugins yet.", none: "No plugins match." },
};

function Row({ item, install, onOpen, onAdd }: { item: Listing; install?: Install; onOpen: () => void; onAdd: () => void }) {
  const unavailable = item.kind === "Connector" && !item.configured;
  return (
    <li className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-card-hover">
      <button type="button" onClick={onOpen} aria-label={item.name} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
        <Logo item={item} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">{item.name}<TrustMark item={item} /></span>
          <span className="block truncate text-xs text-muted">{item.tagline}</span>
        </span>
      </button>
      {unavailable ? <span className="shrink-0 px-2 text-xs text-muted">Coming soon</span>
        : install ? <span role="img" aria-label={`${item.name} is added`} className="grid size-control-md shrink-0 place-items-center text-muted"><Check size={18} /></span>
        : <Button size="icon" variant="secondary" aria-label={`${item.kind === "Connector" ? "Connect" : "Add"} ${item.name}`} onClick={onAdd}><Plus size={18} /></Button>}
    </li>
  );
}

// One column that may shrink below its longest line, so a long tagline is cut off instead of widening the page on a phone.
const grid = "grid grid-cols-[minmax(0,1fr)] gap-x-6 sm:grid-cols-2";

export default function Marketplace({ api: supplied }: { api?: MarketplaceApi }) {
  const [api] = useState<MarketplaceApi>(() => supplied ?? (new URLSearchParams(window.location.search).get("demo") === "agents" ? new FakeMarketplaceApi() : new RealMarketplaceApi()));
  const [all, setAll] = useState<Listing[]>([]);
  const [installed, setInstalled] = useState<Install[]>([]);
  const [mine, setMine] = useState<Skill[]>([]);
  const [tab, setTab] = useState<Tab>("skills");
  const [scope, setScope] = useState<Scope>("discover");
  const [text, setText] = useState("");
  const [selected, setSelected] = useState<Listing | null>(null);
  const [consent, setConsent] = useState<Listing | null>(null);
  const [permissions, setPermissions] = useState<Permissions>({});
  const [writing, setWriting] = useState<{ skill?: Skill } | null>(null);
  const [uploading, setUploading] = useState(false);
  const [addingConnector, setAddingConnector] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
    try {
      const [items, saved, skills] = await Promise.all([api.list({}), api.installs(), api.skills ? api.skills.list() : Promise.resolve([] as Skill[])]);
      setAll(items.filter((i) => i.kind !== "Agent")); setInstalled(saved); setMine(skills); setError("");
    } catch { setError("We could not load the Marketplace. Please try again."); }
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
  const query = text.trim().toLowerCase();
  const matches = (i: { name: string; tagline?: string; description?: string }) => !query || [i.name, i.tagline ?? "", i.description ?? ""].some((v) => v.toLowerCase().includes(query));
  const attention = installed.filter((i) => i.connection === "attention").length;
  const perform = async (action: () => Promise<void>) => {
    setBusy(true); setError("");
    try { await action(); await refresh(); }
    catch (e) { setError(e instanceof Error && e.message ? e.message : "That did not work. Try again."); }
    finally { setBusy(false); }
  };
  const openConsent = (item: Listing, current?: Install) => { setPermissions(current ? { ...current.permissions } : defaults(item)); setConsent(item); };
  const startConnect = async (item: Listing) => {
    if (!api.connect) return api.install(item.id, permissions);
    try { sessionStorage.setItem(`${PENDING}.${item.id}`, JSON.stringify(permissions)); } catch { /* choices fall back to the defaults */ }
    const url = await api.connect(item.id);
    if (url) { window.location.assign(url); return; }
    await refresh();
  };
  const connectPart = (part: Listing) => { setPermissions(defaults(part)); void perform(() => startConnect(part)); };
  const confirm = () => consent && perform(async () => {
    const existing = !!find(consent.id);
    if (existing) await api.setPermissions(consent.id, permissions);
    else if (consent.kind === "Connector") await startConnect(consent);
    else await api.install(consent.id, permissions);
    setConsent(null);
  });
  /** Adding from a list: a plugin or a skill that only reads goes in straight away; anything else asks what it may do first. */
  const add = (item: Listing) => {
    if (item.kind === "Plugin" || simple(item)) void perform(async () => { await api.install(item.id, defaults(item)); if (item.kind === "Plugin") toast.success(`${item.name} added. Connect its apps from its page.`); });
    else openConsent(item);
  };
  const open = (item: Listing) => setSelected(item);
  /** Add by address, then connect straight away. A server that cannot be reached is taken out again so nothing half-added is left. */
  const addConnector = async (draft: CustomDraft) => {
    const made = await api.custom!.add(draft);
    const own = defaults(made);
    setPermissions(own);
    try { sessionStorage.setItem(`${PENDING}.${made.id}`, JSON.stringify(own)); } catch { /* the defaults apply */ }
    try {
      const url = await api.connect!(made.id);
      if (url) { window.location.assign(url); return; }
    } catch (e) {
      await api.remove(made.id).catch(() => undefined);
      throw new Error(`Could not connect to that address${e instanceof Error && e.message ? `: ${e.message}` : "."}`);
    }
    toast.success(`${made.name} connected`);
    setTab("connectors"); setScope("yours"); await refresh();
  };

  const rows = (items: Listing[]) => <ul className={grid}>{items.map((item) => <Row key={item.id} item={item} install={find(item.id)} onOpen={() => open(item)} onAdd={() => add(item)} />)}</ul>;
  const heading = (title: string, hint?: string) => <div className="mb-1 mt-6 px-2 first:mt-0"><h2 className="text-sm font-semibold">{title}</h2>{hint && <p className="text-xs text-muted">{hint}</p>}</div>;

  const live = selected ? all.find((i) => i.id === selected.id) ?? selected : null;
  const currentConsent = consent ? all.find((i) => i.id === consent.id) ?? consent : null;
  const parts = live?.includes ? live.includes.map((id) => all.find((i) => i.id === id)).filter((p): p is Listing => !!p) : [];

  const pool = all.filter((i) => inTab(i, tab) && matches(i));
  const discover = () => {
    if (loading) return <p aria-busy="true" className="py-12 text-center text-sm text-muted">Loading…</p>;
    if (pool.length === 0) return <p className="py-16 text-center text-sm text-muted">{words[tab].none}</p>;
    if (tab === "connectors") {
      const builtIn = pool.filter((i) => i.kind === "Tool");
      const outside = pool.filter((i) => i.kind === "Connector" && !isCustom(i)).sort((a, b) => Number(b.configured !== false) - Number(a.configured !== false));
      // A service that only reads and needs no account: nothing to sign in to, but your question does go to it.
      const open = outside.filter((i) => i.configured && !i.needs && i.permissions.every((p) => p.group === "read"));
      const apps = outside.filter((i) => !open.includes(i));
      return <>{builtIn.length > 0 && <>{heading("Built in", "What comes with Loamz.")}{rows(builtIn)}</>}{open.length > 0 && <>{heading("Open services", "No account needed. What you ask is sent to the service.")}{rows(open)}</>}{apps.length > 0 && <>{heading("Apps", "Your own accounts. You sign in on the app's own page.")}{rows(apps)}</>}</>;
    }
    if (tab === "plugins") return <>{heading("Bundles", "Skills and connectors that work together, added in one go.")}{rows(pool)}</>;
    return <>{heading("Built in", "Skills from Loamz.")}{rows(pool)}</>;
  };

  const yours = () => {
    const items = installed.map((state) => ({ state, item: all.find((i) => i.id === state.id) })).filter((x): x is { state: Install; item: Listing } => !!x.item && inTab(x.item, tab) && matches(x.item));
    // A connector added by address stays here until it is removed, even if its sign-in was not finished.
    const waiting = tab === "connectors" ? all.filter((i) => isCustom(i) && !find(i.id) && matches(i)) : [];
    const own = tab === "skills" ? mine.filter(matches) : [];
    if (items.length + own.length + waiting.length === 0) {
      return <div className="py-16 text-center"><p className="text-sm text-muted">{query ? words[tab].none : words[tab].empty}</p><Button className="mt-3" onClick={() => setScope("discover")}>Discover {TABS.find((t) => t.id === tab)?.label.toLowerCase()}</Button></div>;
    }
    return (
      <ul className="space-y-0.5">
        {own.map((skill) => (
          <li key={skill.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-card-hover">
            <button type="button" aria-label={`${skill.name}, edit`} onClick={() => setWriting({ skill })} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
              <IconTile icon={Sparkles} tone="#8b5cf6" size={40} />
              <span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{skill.name}</span><span className="block truncate text-xs text-muted">{skill.description}</span></span>
            </button>
            <Button variant="ghost" size="icon" aria-label={`Edit ${skill.name}`} onClick={() => setWriting({ skill })}><Pencil /></Button>
            <Button variant="ghost" size="icon" aria-label={`Delete ${skill.name}`} className="text-danger" onClick={() => void perform(async () => { await api.skills?.remove(skill.id); })}><Trash2 /></Button>
            <Switch checked={skill.enabled} label={`${skill.enabled ? "Turn off" : "Turn on"} ${skill.name}`} disabled={busy} onChange={(on) => void perform(async () => { await api.skills?.update(skill.id, { enabled: on }); })} />
          </li>
        ))}
        {waiting.map((item) => (
          <li key={item.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-card-hover">
            <button type="button" aria-label={`${item.name}, manage`} onClick={() => open(item)} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
              <Logo item={item} /><span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{item.name}</span><span className="block truncate text-xs text-muted">Not connected</span></span>
            </button>
            <Button disabled={busy} onClick={() => void perform(() => startConnect(item))}>Connect</Button>
          </li>
        ))}
        {items.map(({ state, item }) => (
          <li key={item.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-card-hover">
            <button type="button" aria-label={`${item.name}, manage`} onClick={() => open(item)} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
              <Logo item={item} /><span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{item.name}</span>
              <span className="block truncate text-xs text-muted">{state.connection === "attention" ? "Connection needs attention" : state.enabled ? "On" : "Off"}</span></span>
            </button>
            <Switch checked={state.enabled} label={`${state.enabled ? "Turn off" : "Turn on"} ${item.name}`} disabled={busy} onChange={(on) => void perform(() => api.setEnabled(item.id, on))} />
          </li>
        ))}
      </ul>
    );
  };

  return (
    <div className="marketplace flex min-h-0 flex-1 flex-col overflow-y-auto px-4 py-5 max-lg:pt-[var(--menu-room,3.5rem)] sm:px-8" aria-label="Marketplace">
      {live && live.kind === "Plugin" ? (
        <PluginDetail item={live} parts={parts} installs={installed} installed={!!find(live.id)} busy={busy} onBack={() => setSelected(null)}
          onAdd={() => add(live)} onRemove={() => void perform(async () => { await api.remove(live.id); })} onOpen={open} onConnect={connectPart} />
      ) : live ? (
        <Detail item={live} install={find(live.id)} busy={busy} onBack={() => setSelected(null)} onAdd={() => (simple(live) ? add(live) : openConsent(live))} onManage={() => openConsent(live, find(live.id))}
          onToggle={() => void perform(() => api.setEnabled(live.id, !find(live.id)?.enabled))} onRemove={() => void perform(async () => { await api.remove(live.id); setSelected(null); })}
          onReconnect={() => void perform(() => startConnect(live))} />
      ) : (
        <div className="mx-auto w-full max-w-4xl">
          <h1 className="text-2xl font-semibold tracking-tight">Customize</h1>
          <div role="tablist" aria-label="What to customize" className="mt-4 flex flex-wrap items-center gap-2">
            {TABS.map((t) => (
              <button key={t.id} type="button" role="tab" aria-selected={tab === t.id} onClick={() => setTab(t.id)}
                className={`h-9 cursor-pointer rounded-md border-0 px-3 text-sm ${tab === t.id ? "bg-card-hover font-medium text-foreground" : "bg-transparent text-muted hover:text-foreground"}`}>{t.label}</button>
            ))}
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-3">
            <Segmented<Scope> label="Yours or discover" value={scope} onChange={setScope} options={[{ value: "yours", label: attention ? `Yours (${attention} need attention)` : "Yours" }, { value: "discover", label: "Discover" }]} />
            <label className="relative min-w-0 flex-1 basis-56">
              <Search size={16} aria-hidden className="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted" />
              <Input size="md" type="search" aria-label="Search" placeholder={words[tab].find} value={text} onChange={(e) => setText(e.target.value)} className="border-transparent bg-card pl-10" />
            </label>
            {api.custom && tab === "connectors" && (
              <Button variant="primary" onClick={() => setAddingConnector(true)}><Plus size={16} /> Add custom connector</Button>
            )}
            {api.skills && tab === "skills" && (
              <Menu>
                <MenuTrigger asChild><Button variant="primary"><Plus size={16} /> Add <ChevronDown size={14} /></Button></MenuTrigger>
                <MenuContent align="end">
                  <MenuItem onSelect={() => setUploading(true)}><Upload size={16} /> Upload a skill</MenuItem>
                  <MenuItem onSelect={() => setWriting({})}><PenLine size={16} /> Create a skill</MenuItem>
                </MenuContent>
              </Menu>
            )}
          </div>
          <div className="mt-4">{scope === "yours" ? yours() : discover()}</div>
        </div>
      )}
      {error && <div role="alert" className="mx-auto mt-4 w-full max-w-4xl text-sm text-danger">{error} <Button onClick={() => void refresh()}>Try again</Button></div>}
      <Consent item={currentConsent} permissions={permissions} onChange={setPermissions} existing={!!currentConsent && !!find(currentConsent.id)} busy={busy} onCancel={() => setConsent(null)} onConfirm={() => void confirm()} />
      {api.custom && <AddConnector open={addingConnector} onClose={() => setAddingConnector(false)} onAdd={addConnector} />}
      {api.skills && (
        <>
          <SkillForm open={writing !== null} skill={writing?.skill} onClose={() => setWriting(null)}
            onSave={async (draft) => { if (writing?.skill) await api.skills!.update(writing.skill.id, draft); else await api.skills!.create(draft); setTab("skills"); setScope("yours"); await refresh(); }} />
          <UploadSkill open={uploading} onClose={() => setUploading(false)} onUpload={(file) => api.skills!.upload(file)}
            onDone={(made) => { toast.success(made.length === 1 ? `${made[0].name} added` : `${made.length} skills added`); setTab("skills"); setScope("yours"); void refresh(); }} />
        </>
      )}
    </div>
  );
}
