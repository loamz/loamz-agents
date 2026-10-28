"use client";

import { ChevronRight } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Input, Segmented } from "../../../../design";
import type { ConnectorTool } from "../../../marketplace/api";
import type { ToolAccess } from "../../lib/api/agents";

type Mode = "off" | "ask" | "allow";
type Entry = ToolAccess[string];

/** The choices a connector starts with for a new agent: what we know only reads is on and runs on its own; a tool the server itself calls read-only is on but asks (we do not take its word for it); anything that changes or deletes is off. */
export const startingTools = (tools: ConnectorTool[]): Entry =>
  Object.fromEntries(tools.flatMap((t): [string, "allow" | "ask"][] => (t.group === "read" ? [[t.name, "allow"]] : t.readHint ? [[t.name, "ask"]] : [])));

const readOptions: { value: Mode; label: string }[] = [{ value: "off", label: "Off" }, { value: "ask", label: "Ask" }, { value: "allow", label: "Allow" }];
const changeOptions: { value: Mode; label: string }[] = [{ value: "off", label: "Off" }, { value: "ask", label: "Ask" }];

/**
 * "Tools this agent can use": what a connected connector offers, each tool off, asking first, or allowed. The person's own choices for the whole
 * connector (in the Marketplace) are the ceiling: this narrows them for one agent and never widens them. A tool that changes or deletes can only be
 * off or ask. A connector nobody has chosen tools for offers everything the person allows.
 */
export function ToolPicker({ name, load, value, onChange, startWith }: {
  name: string;
  load: () => Promise<ConnectorTool[]>;
  value: Entry | undefined;
  onChange: (next: Entry) => void;
  /** A new agent: tick the reads as soon as the tools are known. */
  startWith: boolean;
}) {
  const [tools, setTools] = useState<ConnectorTool[] | null>(null);
  const [problem, setProblem] = useState("");
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState("");
  useEffect(() => {
    let alive = true;
    load().then((t) => {
      if (!alive) return;
      setTools(t);
      if (startWith && value === undefined) onChange(startingTools(t));
    }, (e) => alive && setProblem(e instanceof Error && e.message ? e.message : "The tools could not be listed."));
    return () => { alive = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per connector; the choices are the parent's
  }, []);

  const shown = useMemo(() => (tools ?? []).filter((t) => !find.trim() || `${t.name} ${t.description}`.toLowerCase().includes(find.trim().toLowerCase())), [tools, find]);
  if (problem) return <p className="pl-11 pt-2 text-xs text-muted">{problem}</p>;
  if (!tools) return <p className="pl-11 pt-2 text-xs text-muted">Loading tools…</p>;
  const mode = (t: ConnectorTool): Mode => (value === undefined ? "ask" : (value[t.name] ?? "off"));
  const set = (t: ConnectorTool, m: Mode) => {
    const next: Entry = { ...(value ?? startingTools(tools)) };
    if (m === "off") delete next[t.name]; else next[t.name] = m;
    onChange(next);
  };
  const on = value === undefined ? tools.length : tools.filter((t) => value[t.name]).length;
  const many = tools.length > 6;
  return (
    <div className="pl-11 pt-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex cursor-pointer items-center gap-1 border-0 bg-transparent p-0 text-xs font-medium text-foreground">
        <ChevronRight className={`icon-free size-3.5 transition-transform ${open ? "rotate-90" : ""}`} aria-hidden />
        Tools it can use: {on} of {tools.length}
      </button>
      {open && (
        <div className="mt-2 space-y-2">
          <div className="flex flex-wrap items-center gap-2">
            {many && <Input size="sm" type="search" aria-label={`Search ${name} tools`} placeholder="Search tools" value={find} onChange={(e) => setFind(e.target.value)} className="h-7 max-w-48 border-transparent bg-background" />}
            <button type="button" className="cursor-pointer border-0 bg-transparent p-0 text-xs text-accent" onClick={() => onChange(startingTools(tools))}>Reads only</button>
            <button type="button" className="cursor-pointer border-0 bg-transparent p-0 text-xs text-accent" onClick={() => onChange(Object.fromEntries(tools.map((t) => [t.name, t.group === "read" ? "allow" : "ask"])) as Entry)}>All (writes ask first)</button>
            <button type="button" className="cursor-pointer border-0 bg-transparent p-0 text-xs text-accent" onClick={() => onChange({})}>None</button>
          </div>
          <ul className="max-h-72 space-y-1.5 overflow-y-auto pr-1">
            {shown.map((t) => (
              <li key={t.name} className="flex flex-wrap items-center justify-between gap-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-mono text-xs text-foreground">{t.name}</span>
                  <span className="block truncate text-xs text-muted">{t.group === "read" ? "Reads" : t.group === "delete" ? "Deletes" : "Changes things"}{t.description ? `: ${t.description}` : ""}</span>
                </span>
                <Segmented label={`${name}: ${t.name}`} value={mode(t)} onChange={(v) => set(t, v)} options={t.group === "read" ? readOptions : changeOptions} className="h-7" />
              </li>
            ))}
            {shown.length === 0 && <li className="text-xs text-muted">No tools match.</li>}
          </ul>
          <p className="text-xs text-muted">Anything off is not shown to this agent at all. Your own choices for {name} in the Marketplace still apply on top.</p>
        </div>
      )}
    </div>
  );
}
