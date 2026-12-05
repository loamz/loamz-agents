"use client";

import { ArrowLeft } from "lucide-react";
import { useState } from "react";
import { Button, Pane } from "@/src/design";
import type { Installed, Listing } from "@/src/lib/api";
import { Logo } from "./Logo";

type Tab = "overview" | "skills" | "connectors";

/** A plugin's page: what it is, the skills it brings and the connectors/tools it bundles. */
export function PluginDetail({
  item,
  parts,
  installs,
  installed,
  busy,
  error,
  onBack,
  onAdd,
  onRemove,
  onOpen,
}: {
  item: Listing;
  parts: Listing[];
  installs: Installed[];
  installed: boolean;
  busy: boolean;
  error?: string;
  onBack: () => void;
  onAdd: () => void;
  onRemove: () => void;
  onOpen: (part: Listing) => void;
}) {
  const [tab, setTab] = useState<Tab>("overview");
  const skills = parts.filter((p) => p.kind === "skill");
  const connectors = parts.filter((p) => p.kind === "connector" || p.kind === "tool");
  const isAdded = (part: Listing) => installs.some((i) => i.id === part.id);
  const tabs: { id: Tab; label: string; count?: number }[] = [
    { id: "overview", label: "Overview" },
    { id: "skills", label: "Skills", count: skills.length },
    { id: "connectors", label: "Connectors", count: connectors.length },
  ];

  const list = (items: Listing[]) => (
    <ul className="space-y-1">
      {items.map((p) => (
        <li key={p.id} className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-card-hover">
          <button
            type="button"
            onClick={() => onOpen(p)}
            className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit"
          >
            <Logo item={p} size={36} />
            <span className="min-w-0">
              <span className="block text-sm font-medium text-foreground">{p.name}</span>
              <span className="block truncate text-xs text-muted">{p.tagline}</span>
            </span>
          </button>
          <span className={`text-xs ${isAdded(p) ? "font-medium text-success" : "text-muted"}`}>
            {isAdded(p) ? "Added" : "Not added"}
          </span>
        </li>
      ))}
    </ul>
  );

  return (
    <Pane>
      <div className="mx-auto w-full max-w-4xl">
        <Button variant="ghost" onClick={onBack}>
          <ArrowLeft size={16} /> Plugins
        </Button>
        <header className="mt-4 flex flex-wrap items-center gap-4">
          <Logo item={item} size={56} />
          <div className="min-w-0 flex-1">
            <h1 className="text-xl font-semibold">{item.name}</h1>
            <p className="mt-0.5 text-sm text-muted">
              by {item.publisher} · {skills.length} {skills.length === 1 ? "skill" : "skills"} · {connectors.length}{" "}
              {connectors.length === 1 ? "connector" : "connectors"}
            </p>
          </div>
          {installed ? (
            <Button variant="danger" disabled={busy} onClick={onRemove}>
              Remove
            </Button>
          ) : (
            <Button variant="primary" disabled={busy} onClick={onAdd}>
              Add
            </Button>
          )}
        </header>
        {error && (
          <div role="alert" className="mt-4 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger">
            {error}
          </div>
        )}
        <div role="tablist" aria-label="Plugin sections" className="mt-6 flex gap-5">
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              onClick={() => setTab(t.id)}
              className={`cursor-pointer border-0 border-b-2 bg-transparent px-0 pb-2 text-sm ${
                tab === t.id
                  ? "border-foreground font-medium text-foreground"
                  : "border-transparent text-muted hover:text-foreground"
              }`}
            >
              {t.label}
              {t.count !== undefined && <span className="ml-1.5 text-muted">{t.count}</span>}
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
                <p className="mt-2">
                  <span className="rounded-full bg-card px-3 py-1 text-xs text-foreground">{item.category}</span>
                </p>
              </>
            )}
            {tab === "skills" && (skills.length ? list(skills) : <p className="text-sm text-muted">This plugin has no skills.</p>)}
            {tab === "connectors" &&
              (connectors.length ? list(connectors) : <p className="text-sm text-muted">This plugin has no connectors.</p>)}
          </div>
          <aside aria-label="Connectors in this plugin" className="self-start rounded-2xl bg-card p-4">
            <h2 className="text-xs text-muted">Connectors &amp; tools</h2>
            {connectors.length === 0 ? (
              <p className="mt-3 text-sm text-muted">None</p>
            ) : (
              <ul className="mt-3 space-y-3">
                {connectors.map((p) => (
                  <li key={p.id} className="flex items-center gap-2.5 text-sm">
                    <Logo item={p} size={24} />
                    <span className="min-w-0 flex-1 truncate">{p.name}</span>
                    <span className={`text-xs ${isAdded(p) ? "text-success" : "text-muted"}`}>
                      {isAdded(p) ? "Added" : "Not added"}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            <p className="mt-4 text-xs text-muted">
              Adding a plugin bundles its skills and tools with safe starting permissions.
            </p>
          </aside>
        </div>
      </div>
    </Pane>
  );
}
