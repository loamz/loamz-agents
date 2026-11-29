"use client";

import { useMemo, useState } from "react";
import { Bot, Brain, Clock, LayoutDashboard, ListChecks, Plus, Search, Sparkles, X, type LucideIcon } from "lucide-react";
import { Button, Dialog, DialogContent, Input, Section, Segmented } from "../../../../design";
import { IconTile, Logo, TONES } from "../../../marketplace/Logo";
import type { Choice, Install, Listing, Permissions, Skill } from "../../../marketplace/api";
import type { ToolAccess, ToolInfo } from "../../lib/api/agents";
import type { ConnectorTool } from "../../../marketplace/api";
import { ToolPicker } from "./ToolPicker";

/** The tools every deployment has, in plain words. Internal plumbing (managing skills, chaining tools in code) is never offered here. */
const BUILT_IN: Record<string, { name: string; tagline: string; icon: LucideIcon }> = {
  manage_tasks: { name: "Task board", tagline: "Keeps a visible list of steps for longer work", icon: ListChecks },
  rich_ui: { name: "Rich pages", tagline: "Answers with tables, charts and cards", icon: LayoutDashboard },
  ask_agent: { name: "Ask your other agents", tagline: "Hands a piece of work to another of your agents", icon: Bot },
};

/** Every agent runs code on its own files, so these are part of every agent and never something to add. */
const INCLUDED = new Set(["code-interpreter", "documents"]);

/** The safe starting choices of an item: reading allowed, anything that changes things asks. */
export const defaultsOf = (item: Listing): Permissions => Object.fromEntries(item.permissions.map((p) => [p.group, p.default]));
const sensitive = (item: Listing) => item.permissions.some((p) => p.group !== "read");
const CHOICES: { value: Choice; label: string }[] = [{ value: "allow", label: "Allow" }, { value: "ask", label: "Ask" }, { value: "block", label: "Block" }];

type Kind = "Skill" | "Tool";
const WORDS: Record<Kind, { title: string; description: string; add: string; empty: string }> = {
  Skill: { title: "Skills", description: "What it knows how to do well.", add: "Add a skill", empty: "No skills yet." },
  Tool: { title: "Connectors", description: "What it can reach and do: Loamz's own built-in connectors, and your apps with your sign-in. Anything that changes something asks you first.", add: "Add a connector", empty: "No connectors yet." },
};

type Entry = { key: string; name: string; tagline: string; logo: React.ReactNode; status?: React.ReactNode; item?: Listing };

/**
 * What an agent can use: skills, tools and connectors, from the same catalog as the Marketplace, plus the built-in tools. A new agent starts with
 * nothing here; each group lists what was chosen and adds more from a short list.
 */
export function Abilities({
  abilities,
  builtIns,
  onChange,
  catalog,
  installs,
  tools,
  onConnect,
  permissions,
  onPermissions,
  mine = [],
  toolAccess,
  onToolAccess,
  loadTools,
  fresh = false,
}: {
  abilities: string[];
  builtIns: string[];
  onChange: (abilities: string[], builtIns: string[]) => void;
  catalog: Listing[];
  installs: Install[];
  tools: ToolInfo[];
  /** Sends the person to the vendor's sign-in for a connector, keeping what they have typed. */
  onConnect: (item: Listing) => void;
  /** What each chosen item may do, for the ones that can change things (kept with the person's Marketplace choices). */
  permissions: Record<string, Permissions>;
  onPermissions: (id: string, permissions: Permissions) => void;
  /** The person's own skills (their SKILL.md files), which an agent can be given too under `skill:<id>`. */
  mine?: Skill[];
  /** Which tools of each connected connector this agent may use, and the way to change that. */
  toolAccess: ToolAccess;
  onToolAccess: (id: string, tools: ToolAccess[string]) => void;
  loadTools: (id: string) => Promise<ConnectorTool[]>;
  /** A new agent: a connector it is given starts with only its reads ticked. */
  fresh?: boolean;
}) {
  const [picking, setPicking] = useState<Kind | null>(null);
  const [pluginOpen, setPluginOpen] = useState(false);
  const [find, setFind] = useState("");
  const [side, setSide] = useState<"built-in" | "yours" | "external">("built-in");
  const ownById = useMemo(() => new Map(mine.map((s) => [`skill:${s.id}`, s])), [mine]);
  const byId = useMemo(() => new Map(catalog.map((i) => [i.id, i])), [catalog]);
  const offered = tools.filter((t) => BUILT_IN[t.name]);
  const connected = (id: string) => installs.find((i) => i.id === id)?.connection === "connected";

  const remove = (key: string) =>
    key.startsWith("builtin:") ? onChange(abilities, builtIns.filter((n) => `builtin:${n}` !== key)) : onChange(abilities.filter((id) => id !== key), builtIns);

  const chosen = (kind: Kind): Entry[] => {
    const fromCatalog = abilities
      .map((id) => byId.get(id))
      // An app's connector brings that app's tools, so it is one of the agent's tools (an external one).
      .filter((i): i is Listing => !!i && (i.kind === kind || (kind === "Tool" && i.kind === "Connector")))
      .map((i) => ({
        key: i.id,
        name: i.name,
        tagline: i.tagline,
        logo: <Logo item={i} size={32} />,
        item: i,
        status:
          i.kind !== "Connector" ? undefined : connected(i.id) ? (
            <span className="text-xs font-medium text-success">Connected</span>
          ) : i.configured ? (
            <Button size="sm" variant="secondary" onClick={() => onConnect(i)}>Connect</Button>
          ) : (
            <span className="text-xs text-muted">Coming soon</span>
          ),
      }));
    if (kind === "Skill") {
      const own = abilities.filter((id) => ownById.has(id)).map((id) => {
        const sk = ownById.get(id)!;
        return { key: id, name: sk.name, tagline: sk.description, logo: <IconTile icon={Sparkles} tone="#8b5cf6" size={32} /> } as Entry;
      });
      return [...own, ...fromCatalog];
    }
    if (kind !== "Tool") return fromCatalog;
    return [
      ...builtIns.filter((n) => BUILT_IN[n]).map((n) => {
        const b = BUILT_IN[n];
        return { key: `builtin:${n}`, name: b.name, tagline: b.tagline, logo: <IconTile icon={b.icon} tone={TONES[n]} size={32} /> };
      }),
      ...fromCatalog,
    ];
  };

  const available = (kind: Kind) => {
    const q = find.trim().toLowerCase();
    const hit = (s: string) => !q || s.toLowerCase().includes(q);
    const items = catalog.filter((i) => (i.kind === kind || (kind === "Tool" && i.kind === "Connector")) && !INCLUDED.has(i.id) && !abilities.includes(i.id) && (hit(i.name) || hit(i.tagline)));
    const extras = kind === "Tool" ? offered.filter((t) => !builtIns.includes(t.name) && (hit(BUILT_IN[t.name].name) || hit(BUILT_IN[t.name].tagline))) : [];
    return { items, extras };
  };

  const group = (kind: Kind) => {
    const list = chosen(kind);
    return (
      <Section filled key={kind} title={WORDS[kind].title} description={WORDS[kind].description}>
        {list.length === 0 ? <p className="pb-2 text-xs text-muted">{WORDS[kind].empty}</p> : (
          <ul className="mb-2 space-y-1">
            {list.map((e) => (
              <li key={e.key} className="rounded-lg px-1 py-1.5">
                <div className="flex items-center gap-3">
                  {e.logo}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium text-foreground">{e.name}</span>
                    <span className="block truncate text-xs text-muted">{e.tagline}</span>
                  </span>
                  {e.status}
                  <Button variant="ghost" size="icon" className="size-8 text-muted" aria-label={`Remove ${e.name}`} onClick={() => remove(e.key)}><X className="icon-free size-4" /></Button>
                </div>
                {/* Something that can change or delete things says, per kind of action, whether it may just do it, asks, or never does. */}
                {e.item?.kind === "Connector" && connected(e.item.id) && (
                  <ToolPicker key={e.item.id} name={e.name} load={() => loadTools(e.item!.id)} value={toolAccess[e.item.id]} onChange={(next) => onToolAccess(e.item!.id, next)} startWith={fresh} />
                )}
                {e.item && e.item.kind !== "Connector" && sensitive(e.item) && (
                  <div className="mt-2 space-y-2 pl-11">
                    {e.item.permissions.filter((p) => p.group !== "read").map((p) => {
                      const current = permissions[e.key] ?? defaultsOf(e.item!);
                      return (
                        <div key={p.group} className="flex flex-wrap items-center justify-between gap-2">
                          <span className="text-xs text-muted">{p.label}</span>
                          <Segmented label={`${e.name}: ${p.label}`} value={current[p.group] ?? p.default} onChange={(v) => onPermissions(e.key, { ...current, [p.group]: v })} options={CHOICES} className="h-7" />
                        </div>
                      );
                    })}
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}
        {kind === "Tool" && (
          <p className="mb-2 flex flex-wrap items-center gap-2 text-xs text-muted">
            Included with every agent:
            {catalog.filter((i) => INCLUDED.has(i.id)).map((i) => <span key={i.id} className="inline-flex items-center gap-1.5 text-foreground"><Logo item={i} size={20} /> {i.name}</span>)}
            <span className="inline-flex items-center gap-1.5 text-foreground"><IconTile icon={Brain} tone="#f43f5e" size={20} /> Memory</span>
            <span className="inline-flex items-center gap-1.5 text-foreground"><IconTile icon={Clock} tone="#0ea5e9" size={20} /> Date and time</span>
          </p>
        )}
        <Button variant="ghost" size="sm" className="-ml-1 text-accent" onClick={() => { setFind(""); setSide("built-in"); setPicking(kind); }}><Plus className="icon-free size-4" /> {WORDS[kind].add}</Button>
      </Section>
    );
  };

  const plugins = catalog.filter((i) => i.kind === "Plugin");
  const addPlugin = (plugin: Listing) => {
    const wanted = (plugin.includes ?? []).filter((id) => !INCLUDED.has(id) && !abilities.includes(id));
    onChange([...abilities, ...wanted], builtIns);
    setPluginOpen(false);
  };
  const pick = picking ? available(picking) : null;
  return (
    <>
      {plugins.length > 0 && (
        <Section filled title="Plugins" description="A bundle of skills and apps, added in one go.">
          <Button variant="ghost" size="sm" className="-ml-1 text-accent" onClick={() => setPluginOpen(true)}><Plus className="icon-free size-4" /> Add a plugin</Button>
        </Section>
      )}
      {group("Skill")}
      {group("Tool")}
      {pluginOpen && (
        <Dialog open onOpenChange={(open) => !open && setPluginOpen(false)}>
          <DialogContent title="Add a plugin">
            <ul className="max-h-96 space-y-1 overflow-y-auto">
              {plugins.map((pl) => {
                const parts = (pl.includes ?? []).map((id) => byId.get(id)).filter((p): p is Listing => !!p && !INCLUDED.has(p.id));
                return (
                  <li key={pl.id}>
                    <button type="button" onClick={() => addPlugin(pl)} className="flex w-full cursor-pointer items-center gap-3 rounded-lg p-2 text-left hover:bg-card-hover">
                      <Logo item={pl} size={36} />
                      <span className="min-w-0 flex-1">
                        <span className="block text-sm font-medium text-foreground">{pl.name}</span>
                        <span className="block truncate text-xs text-muted">{parts.map((p) => p.name).join(", ")}</span>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </DialogContent>
        </Dialog>
      )}
      {picking && pick && (
        <Dialog open onOpenChange={(open) => !open && setPicking(null)}>
          <DialogContent title={WORDS[picking].add}>
            <div className="space-y-3">
              <div className="relative">
                <Search className="icon-free pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
                <Input type="search" autoFocus aria-label={`Search ${WORDS[picking].title.toLowerCase()}`} placeholder="Search" value={find} onChange={(e) => setFind(e.target.value)} className="pl-9" />
              </div>
              {/* Built in: what comes with Loamz. External: what other publishers and apps add. Apps are always external. */}
              {(
                <Segmented label="Where it comes from" value={side} onChange={setSide} options={picking === "Skill" ? [{ value: "built-in", label: "Built in" }, { value: "yours", label: "Yours" }, { value: "external", label: "External" }] : [{ value: "built-in", label: "Built in" }, { value: "external", label: "External" }]} className="w-full [&>button]:flex-1" />
              )}
              <div className="max-h-96 overflow-y-auto">
                {(() => {
                  const external = side === "external";
                  if (picking === "Skill" && side === "yours") {
                    const left = mine.filter((sk) => !abilities.includes(`skill:${sk.id}`) && (!find.trim() || `${sk.name} ${sk.description}`.toLowerCase().includes(find.trim().toLowerCase())));
                    if (left.length === 0) return <p className="px-2 py-6 text-center text-xs text-muted">{mine.length === 0 ? "You have not written any skills yet. Create one in the Marketplace." : "Nothing more to add here."}</p>;
                    return (
                      <ul className="space-y-1">
                        {left.map((sk) => (
                          <li key={sk.id}>
                            <button type="button" onClick={() => { onChange([...abilities, `skill:${sk.id}`], builtIns); setPicking(null); }} className="flex w-full cursor-pointer items-center gap-3 rounded-lg p-2 text-left hover:bg-card-hover">
                              <IconTile icon={Sparkles} tone="#8b5cf6" size={36} />
                              <span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{sk.name}</span><span className="block truncate text-xs text-muted">{sk.description}</span></span>
                            </button>
                          </li>
                        ))}
                      </ul>
                    );
                  }
                  const extras = external ? [] : pick.extras;
                  // Tools: built in are Loamz's own (task board, rich pages, web research…); external are your apps, through their connectors.
                  // Skills: built in are Loamz's own; external are other publishers'.
                  const items = pick.items.filter((i) => (picking === "Tool" ? (i.kind === "Connector") === external : external ? i.publisher !== "Loamz" : i.publisher === "Loamz"));
                  if (extras.length + items.length === 0) {
                    return <p className="px-2 py-6 text-center text-xs text-muted">{external ? `No ${WORDS[picking].title.toLowerCase()} from other publishers yet. They will show here as they arrive in the Marketplace.` : "Nothing more to add here."}</p>;
                  }
                  return (
                    <ul className="space-y-1">
                      {extras.map((t) => {
                        const b = BUILT_IN[t.name];
                        return (
                          <li key={t.name}>
                            <button type="button" onClick={() => { onChange(abilities, [...builtIns, t.name]); setPicking(null); }} className="flex w-full cursor-pointer items-center gap-3 rounded-lg p-2 text-left hover:bg-card-hover">
                              <IconTile icon={b.icon} tone={TONES[t.name]} size={36} />
                              <span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{b.name}</span><span className="block truncate text-xs text-muted">{b.tagline}</span></span>
                            </button>
                          </li>
                        );
                      })}
                      {items.map((i) => (
                        <li key={i.id}>
                          <button type="button" disabled={i.kind === "Connector" && !i.configured} onClick={() => { onChange([...abilities, i.id], builtIns); setPicking(null); }} className="flex w-full cursor-pointer items-center gap-3 rounded-lg p-2 text-left hover:bg-card-hover disabled:cursor-not-allowed disabled:opacity-50">
                            <Logo item={i} size={36} />
                            <span className="min-w-0 flex-1"><span className="block text-sm font-medium text-foreground">{i.name}</span><span className="block truncate text-xs text-muted">{i.tagline}</span></span>
                            {i.kind === "Connector" ? <span className="text-xs text-muted">{!i.configured ? "Coming soon" : connected(i.id) ? "Connected" : "Needs sign-in"}</span> : i.publisher !== "Loamz" && <span className="text-xs text-muted">{i.publisher}</span>}
                          </button>
                        </li>
                      ))}
                    </ul>
                  );
                })()}
              </div>
            </div>
          </DialogContent>
        </Dialog>
      )}
    </>
  );
}
