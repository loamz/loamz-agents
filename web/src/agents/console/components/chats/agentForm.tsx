"use client";

import { useEffect, useState, type ReactNode } from "react";
import { ArrowLeft } from "lucide-react";
import { Abilities, defaultsOf } from "./Abilities";
import { RealMarketplaceApi } from "../../../marketplace/realApi";
import type { Install, Listing, Permissions, Skill } from "../../../marketplace/api";
import { PicturePicker, type Photo } from "./PicturePicker";
import { Button, Input, Section, Select, Textarea, toast } from "../../../../design";
import { CHAT_MODEL_OPTIONS } from "../../lib/model-preferences";
import { api } from "../../lib/api";
import type { Agent, AgentInput, ToolInfo } from "../../lib/api/agents";
import { reportError } from "../../lib/report-error";

/** The pieces that make a new agent and change an existing one, so the two pages cannot drift apart. */

// The picker has no empty choice, so "the deployment's model" is a value of its own.
const DEFAULT_MODEL = "default";

/** A new agent's draft survives a trip to a vendor's sign-in page (Connect), and comes back filled in. */
export const DRAFT = "agent.draft";
export const market = new RealMarketplaceApi();

export const BLANK: AgentInput = { name: "", role: "", instructions: "", allowed_tools: [], abilities: [], tool_access: {}, model: null, look: null };

const same = (a: AgentInput, b: AgentInput) =>
  a.name === b.name && a.role === b.role && a.instructions === b.instructions && a.model === b.model && JSON.stringify(a.look) === JSON.stringify(b.look) && JSON.stringify(a.allowed_tools) === JSON.stringify(b.allowed_tools) && JSON.stringify(a.abilities) === JSON.stringify(b.abilities) && JSON.stringify(a.tool_access) === JSON.stringify(b.tool_access);

export type AgentForm = ReturnType<typeof useAgentForm>;

/** What is being typed, the catalog it chooses from, and saving it. With no agent, a new one; `restore` brings back the one being typed before
 * a reload or a vendor's sign-in. */
export function useAgentForm(agent: Agent | null, restore = false) {
  const initial: AgentInput = agent ? { name: agent.name, role: agent.role, instructions: agent.instructions, allowed_tools: agent.allowed_tools, abilities: agent.abilities ?? [], tool_access: agent.tool_access ?? {}, model: agent.model, look: agent.look ?? null } : BLANK;
  const [value, setValue] = useState<AgentInput>(() => {
    if (agent || !restore) return initial;
    try { const kept = sessionStorage.getItem(DRAFT); if (kept) return { ...BLANK, ...(JSON.parse(kept) as Partial<AgentInput>) }; } catch { /* a fresh form */ }
    return initial;
  });
  const [catalog, setCatalog] = useState<Listing[]>([]);
  const [installs, setInstalls] = useState<Install[]>([]);
  const [mine, setMine] = useState<Skill[]>([]);
  // Permission choices made here; anything not changed keeps what the person chose in the Marketplace, or the safe defaults.
  const [permissions, setPermissions] = useState<Record<string, Permissions>>({});
  const [busy, setBusy] = useState(false);
  // A photo chosen but not saved yet (it goes up with Save or Create, like everything else here), or the wish to take the current one away.
  const [photo, setPhoto] = useState<Photo>(null);
  const choiceFor = (item: Listing): Permissions => permissions[item.id] ?? installs.find((i) => i.id === item.id)?.permissions ?? defaultsOf(item);
  useEffect(() => {
    if (!agent) try {
      const back = sessionStorage.getItem("agent.back");
      sessionStorage.removeItem("agent.back");
      if (back === "connected") {
        toast.success("Connected. You can create the agent now.");
        // The permissions chosen before leaving for the vendor's sign-in are applied now that the connector is there.
        for (const key of Object.keys(sessionStorage).filter((k) => k.startsWith("agent.pending."))) {
          const id = key.slice("agent.pending.".length);
          void market.setPermissions(id, JSON.parse(sessionStorage.getItem(key) ?? "{}") as Permissions).catch(() => undefined);
          sessionStorage.removeItem(key);
        }
      }
      else if (back === "failed") toast.error("Could not connect. The rest of the agent is as you left it.");
    } catch { /* no message */ }
    void Promise.all([market.list({ kind: "All" }), market.installs(), market.skills.list()]).then(([items, saved, own]) => { setCatalog(items); setInstalls(saved); setMine(own); }, () => undefined);
  }, [agent]);

  const dirty = !same(value, initial) || Object.keys(permissions).length > 0 || photo !== null;
  const ready = value.name.trim().length > 0;
  const connected = (id: string) => installs.find((i) => i.id === id)?.connection === "connected";

  /** Saves it, or says why not; the saved agent, or null. */
  const save = async (): Promise<Agent | null> => {
    setBusy(true);
    try {
      const body = { ...value, name: value.name.trim(), role: value.role.trim() };
      // A skill or tool it was given is added to the person's own list too, with the permissions chosen here, so it can run.
      for (const id of value.abilities) {
        const item = catalog.find((i) => i.id === id);
        if (!item) continue;
        const installed = installs.find((i) => i.id === id);
        if (!installed) {
          // A skill is the agent's by name; a tool is also added to the person's own list, with the permissions chosen here.
          if (item.kind === "Tool") await market.install(id, choiceFor(item));
        } else if (permissions[id] && JSON.stringify(permissions[id]) !== JSON.stringify(installed.permissions)) {
          await market.setPermissions(id, permissions[id]);
        }
      }
      let saved = agent ? await api.updateAgent(agent.id, body) : await api.createAgent(body);
      if (!agent) try { sessionStorage.removeItem(DRAFT); } catch { /* nothing kept */ }
      // The agent is saved by now: a picture that fails to go up must not lose it, and its icon is shown meanwhile.
      try {
        if (photo && "file" in photo) saved = await api.setAgentPhoto(saved.id, photo.file);
        else if (photo && agent?.avatar) saved = await api.clearAgentAvatar(saved.id);
      } catch (err) {
        reportError("The agent is saved, but its picture could not be", err);
      }
      setPhoto(null);
      return saved;
    } catch (err) {
      reportError("Couldn't save the agent", err);
      return null;
    } finally {
      setBusy(false);
    }
  };

  /** Off to the vendor's sign-in, keeping what was typed and the permissions chosen, to come back to this page. */
  const connect = async (item: Listing) => {
    try {
      sessionStorage.setItem(DRAFT, JSON.stringify(value));
      sessionStorage.setItem(`agent.pending.${item.id}`, JSON.stringify(choiceFor(item)));
    } catch { /* the form starts again */ }
    try {
      const url = await market.connect(item.id);
      if (url) window.location.assign(url);
    } catch (err) {
      reportError(`Couldn't connect ${item.name}`, err);
    }
  };

  return { agent, initial, value, setValue, photo, setPhoto, catalog, installs, mine, permissions, setPermissions, choiceFor, busy, dirty, ready, connected, save, connect };
}

/** Its name and the line under it in the chats list; a new agent shows the letter it will have as its picture. */
export function IdentityFields({ form }: { form: AgentForm }) {
  const { value, setValue, agent, photo, setPhoto } = form;
  return (
    <Section filled title="Name and job">
      <div className="space-y-4">
        <div className="flex items-center gap-4">
          <PicturePicker name={value.name} avatar={agent?.avatar} look={value.look} onLook={(look) => setValue({ ...value, look })} photo={photo} onPhoto={setPhoto} />
          <label className="block min-w-0 flex-1 space-y-1">
            <span className="text-xs font-medium text-muted">Name</span>
            <Input value={value.name} onChange={(e) => setValue({ ...value, name: e.target.value })} placeholder="e.g. Scout" maxLength={60} className="border-transparent bg-background" />
          </label>
        </div>
        <label className="block space-y-1">
          <span className="text-xs font-medium text-muted">What it does</span>
          <Input value={value.role} onChange={(e) => setValue({ ...value, role: e.target.value })} placeholder="e.g. Finds and summarises sources" maxLength={160} className="border-transparent bg-background" />
          <span className="block text-xs text-muted">One line, shown under its name in your chats.</span>
        </label>
      </div>
    </Section>
  );
}

export function InstructionsField({ form }: { form: AgentForm }) {
  const { value, setValue } = form;
  return (
    <Section filled title="How it works" description="What it does first, how it decides, and what it must never do. It reads this before every reply.">
      <Textarea rows={12} value={value.instructions} onChange={(e) => setValue({ ...value, instructions: e.target.value })} maxLength={8000} placeholder="e.g. Always say where a claim comes from. Keep answers under 200 words." aria-label="Instructions" className="border-transparent bg-background leading-relaxed" />
      <p className="mt-2 text-right text-xs text-muted">{value.instructions.length} of 8000</p>
    </Section>
  );
}

/** Skills, connectors and plugins: what it can reach and do. */
export function AbilitiesField({ form, tools }: { form: AgentForm; tools: ToolInfo[] }) {
  const { value, setValue, catalog, installs, mine, choiceFor, permissions, setPermissions, connect, agent } = form;
  return (
    <Abilities
      abilities={value.abilities}
      // An agent made before abilities had every built-in tool; it is shown that way, and saving makes it explicit.
      builtIns={value.allowed_tools ?? tools.map((t) => t.name)}
      // Taking a connector away takes the tools chosen for it with it.
      onChange={(abilities, builtIns) => setValue({ ...value, abilities, allowed_tools: builtIns, tool_access: Object.fromEntries(Object.entries(value.tool_access).filter(([id]) => abilities.includes(id))) })}
      catalog={catalog}
      installs={installs}
      tools={tools}
      onConnect={(item) => void connect(item)}
      permissions={Object.fromEntries(catalog.filter((i) => value.abilities.includes(i.id)).map((i) => [i.id, choiceFor(i)]))}
      onPermissions={(id, chosen) => setPermissions({ ...permissions, [id]: chosen })}
      mine={mine}
      toolAccess={value.tool_access}
      onToolAccess={(id, chosen) => setValue((v) => ({ ...v, tool_access: { ...v.tool_access, [id]: chosen } }))}
      loadTools={(id) => market.connectorTools(id)}
      fresh={!agent}
    />
  );
}

export function AdvancedField({ form }: { form: AgentForm }) {
  const { value, setValue, agent } = form;
  return (
    <details className="group rounded-2xl bg-card">
      <summary className="flex cursor-pointer list-none items-center justify-between px-5 py-4 text-sm font-semibold text-foreground">
        Advanced
        <span className="text-xs font-normal text-muted">{value.model ? CHAT_MODEL_OPTIONS.find((o) => o.id === value.model)?.label ?? value.model : "Default model"}</span>
      </summary>
      <div className="space-y-2 px-5 pb-5">
        <p className="text-xs font-medium text-muted">Model</p>
        <Select
          className="w-full"
          aria-label="Model"
          value={value.model ?? DEFAULT_MODEL}
          onValueChange={(v) => setValue({ ...value, model: v === DEFAULT_MODEL ? null : v })}
          options={[{ value: DEFAULT_MODEL, label: "Default model" }, ...CHAT_MODEL_OPTIONS.map((o) => ({ value: o.id, label: o.label }))]}
        />
        <p className="text-xs text-muted">{agent?.model ? (agent.sees ? "It can see pictures that are shared with it." : "It reads text only: pictures shared with it are not seen.") : "Leave it on the default unless this agent needs a different one."}</p>
      </div>
    </details>
  );
}

/** A form page whose heading (and its Save or Create) stays in view while the long form scrolls under it. */
export function FormPage({ title, subtitle, onBack, actions, children }: { title: string; subtitle?: string; onBack: () => void; actions: ReactNode; children: ReactNode }) {
  return (
    <div className="scroll-area @container h-full min-h-0 w-full bg-background text-foreground">
      <header className="sticky top-0 z-20 bg-background/95 px-4 pb-3 pt-[var(--menu-room,3.5rem)] backdrop-blur sm:px-8 sm:pt-6">
        <div className="flex items-start gap-3">
          <Button variant="ghost" size="icon" aria-label="Back" onClick={onBack} className="-ml-2 mt-0.5"><ArrowLeft /></Button>
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-2xl font-semibold tracking-tight text-foreground">{title}</h1>
            {subtitle && <p className="mt-1 text-sm text-muted">{subtitle}</p>}
          </div>
          <div className="flex shrink-0 items-center gap-2 pt-1">{actions}</div>
        </div>
      </header>
      <div className="px-4 pb-10 pt-3 sm:px-8">{children}</div>
    </div>
  );
}
