import { ArrowLeft } from "lucide-react";
import { useState } from "react";
import { Button } from "../../design";
import type { Install, Listing } from "./api";
import { Logo } from "./Logo";

type Tab = "overview" | "skills" | "connectors";

/** A plugin's page: what it is, the skills it brings and the apps it connects, with each app's sign-in state at the side. */
export function PluginDetail({ item, parts, installs, installed, busy, onBack, onAdd, onRemove, onOpen, onConnect }: {
  item: Listing; parts: Listing[]; installs: Install[]; installed: boolean; busy: boolean;
  onBack: () => void; onAdd: () => void; onRemove: () => void; onOpen: (part: Listing) => void; onConnect: (part: Listing) => void;
}) {
  const [tab, setTab] = useState<Tab>("overview");
  const skills = parts.filter((p) => p.kind === "Skill");
  const connectors = parts.filter((p) => p.kind === "Connector" || p.kind === "Tool");
  const state = (part: Listing) => installs.find((i) => i.id === part.id)?.connection === "connected" ? "Connected" : part.configured === false ? "Coming soon" : "Not connected";
  const tabs: { id: Tab; label: string; count?: number }[] = [
    { id: "overview", label: "Overview" },
    { id: "skills", label: "Skills", count: skills.length },
    { id: "connectors", label: "Connectors", count: connectors.length },
  ];
  const list = (items: Listing[]) => (
    <ul className="space-y-1">
      {items.map((p) => (
        <li key={p.id} className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-card-hover">
          <button type="button" onClick={() => onOpen(p)} className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit">
            <Logo item={p} size={36} />
            <span className="min-w-0"><span className="block text-sm font-medium text-foreground">{p.name}</span><span className="block truncate text-xs text-muted">{p.tagline}</span></span>
          </button>
          {p.kind === "Connector" && (state(p) === "Not connected" && p.configured !== false
            ? <Button size="sm" variant="secondary" onClick={() => onConnect(p)}>Connect</Button>
            : <span className={`text-xs ${state(p) === "Connected" ? "font-medium text-success" : "text-muted"}`}>{state(p)}</span>)}
        </li>
      ))}
    </ul>
  );
  return (
    <div className="mx-auto w-full max-w-4xl">
      <Button variant="ghost" onClick={onBack}><ArrowLeft size={16} /> Plugins</Button>
      <header className="mt-4 flex flex-wrap items-center gap-4">
        <Logo item={item} size={56} />
        <div className="min-w-0 flex-1">
          <h1 className="text-xl font-semibold">{item.name}</h1>
          <p className="mt-0.5 text-sm text-muted">by {item.publisher} · {skills.length} {skills.length === 1 ? "skill" : "skills"} · {connectors.length} {connectors.length === 1 ? "connector" : "connectors"}</p>
        </div>
        {installed ? <Button variant="danger" disabled={busy} onClick={onRemove}>Remove</Button> : <Button variant="primary" disabled={busy} onClick={onAdd}>Add</Button>}
      </header>
      <div role="tablist" aria-label="Plugin sections" className="mt-6 flex gap-5">
        {tabs.map((t) => (
          <button key={t.id} type="button" role="tab" aria-selected={tab === t.id} onClick={() => setTab(t.id)}
            className={`cursor-pointer border-0 border-b-2 bg-transparent px-0 pb-2 text-sm ${tab === t.id ? "border-foreground font-medium text-foreground" : "border-transparent text-muted hover:text-foreground"}`}>
            {t.label}{t.count !== undefined && <span className="ml-1.5 text-muted">{t.count}</span>}
          </button>
        ))}
      </div>
      <div className="mt-6 grid gap-8 md:grid-cols-[minmax(0,1fr)_17rem]">
        <div className="min-w-0" role="tabpanel">
          {tab === "overview" && (
            <>
              <h2 className="text-xs uppercase tracking-wide text-muted">Description</h2>
              <p className="mt-2 text-sm leading-relaxed">{item.description}</p>
              <h2 className="mt-6 text-xs uppercase tracking-wide text-muted">Category</h2>
              <p className="mt-2"><span className="rounded-full bg-card px-3 py-1 text-xs text-foreground">{item.category}</span></p>
            </>
          )}
          {tab === "skills" && (skills.length ? list(skills) : <p className="text-sm text-muted">This plugin has no skills.</p>)}
          {tab === "connectors" && (connectors.length ? list(connectors) : <p className="text-sm text-muted">This plugin has no connectors.</p>)}
        </div>
        <aside aria-label="Connectors in this plugin" className="self-start rounded-2xl bg-card p-4">
          <h2 className="text-xs text-muted">Connectors &amp; tools</h2>
          {connectors.length === 0 ? <p className="mt-3 text-sm text-muted">None</p> : (
            <ul className="mt-3 space-y-3">
              {connectors.map((p) => (
                <li key={p.id} className="flex items-center gap-2.5 text-sm">
                  <Logo item={p} size={24} /><span className="min-w-0 flex-1 truncate">{p.name}</span>
                  {p.kind === "Connector" && <span className={`text-xs ${state(p) === "Connected" ? "text-success" : "text-muted"}`}>{state(p)}</span>}
                </li>
              ))}
            </ul>
          )}
          <p className="mt-4 text-xs text-muted">Adding a plugin does not sign you in to anything. Connect each app from here or from your agent.</p>
        </aside>
      </div>
    </div>
  );
}
