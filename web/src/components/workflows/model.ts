import type { Step, WorkflowDefinition } from "@/src/lib/api";

export type StepKind = Step["kind"];

export const STEP_KINDS: { kind: StepKind; label: string; blurb: string }[] = [
  { kind: "agent", label: "Agent", blurb: "An agent runs a prompt" },
  { kind: "approval", label: "Approval", blurb: "A person approves or refuses" },
];

/** Steps in columns: a step sits one column right of the deepest step it needs, and in the order of the definition within a column. */
export function layout(steps: readonly Step[]): { columns: string[][]; depth: Map<string, number> } {
  const byId = new Map(steps.map((s) => [s.id, s]));
  const depth = new Map<string, number>();
  const of = (id: string, seen: Set<string>): number => {
    const known = depth.get(id);
    if (known !== undefined) return known;
    const step = byId.get(id);
    if (!step || seen.has(id)) return 0;
    seen.add(id);
    const needs = step.needs ?? [];
    const d = needs.length ? 1 + Math.max(...needs.map((n) => of(n, new Set(seen)))) : 0;
    depth.set(id, d);
    return d;
  };
  for (const s of steps) of(s.id, new Set());
  const columns: string[][] = [];
  for (const s of steps) (columns[depth.get(s.id) ?? 0] ??= []).push(s.id);
  return { columns: columns.map((c) => c ?? []), depth };
}

export function summary(s: Step, agents: Record<string, string> = {}): string {
  if (s.kind === "agent") {
    const who = agents[s.agent_id] ?? (s.agent_id || "no agent");
    return s.prompt ? `${who}: ${s.prompt}` : who;
  }
  return s.message || "Approval gate";
}

/** A step id that is free: `agent`, `agent-2`, … (letters, digits, - and _; the server's rule). */
export function freshId(steps: readonly Step[], kind: StepKind): string {
  const taken = new Set(steps.map((s) => s.id));
  if (!taken.has(kind)) return kind;
  for (let i = 2; ; i++) if (!taken.has(`${kind}-${i}`)) return `${kind}-${i}`;
}

export function newStep(steps: readonly Step[], kind: StepKind, after: string | null, agentId = ""): Step {
  const id = freshId(steps, kind);
  const needs = after ? [after] : [];
  if (kind === "agent") return { id, kind, needs, agent_id: agentId, prompt: "{{ input.task }}" };
  return { id, kind, needs, message: "Approve to continue?" };
}

/** Takes a step out, and every mention of it in `needs`; what needed it now needs what it needed. */
export function removeStep(d: WorkflowDefinition, id: string): WorkflowDefinition {
  const gone = d.steps.find((s) => s.id === id);
  const inherits = gone?.needs ?? [];
  const steps = d.steps
    .filter((s) => s.id !== id)
    .map((s) => {
      const cur = s.needs ?? [];
      const needs = cur.includes(id) ? [...new Set([...cur.filter((n) => n !== id), ...inherits])] : cur;
      return { ...s, needs };
    });
  return { ...d, steps };
}

/** Renames a step and every mention of it in `needs` and `{{ steps.<id>.… }}` template expressions. */
export function renameStep(d: WorkflowDefinition, from: string, to: string): WorkflowDefinition {
  const swap = (id: string) => (id === from ? to : id);
  const replaceRefs = (text: string) =>
    text.replace(new RegExp(`(\\{\\{\\s*steps\\.)${escapeRegExp(from)}(\\.|\\s*\\}\\})`, "g"), `$1${to}$2`);
  return {
    ...d,
    steps: d.steps.map((s) => {
      const needs = (s.needs ?? []).map(swap);
      if (s.kind === "agent") {
        return { ...s, id: swap(s.id), needs, prompt: replaceRefs(s.prompt) };
      }
      return { ...s, id: swap(s.id), needs, message: replaceRefs(s.message) };
    }),
  };
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Would `from → to` close a loop? (`to` already leads to `from`.) */
export function wouldLoop(steps: readonly Step[], from: string, to: string): boolean {
  const needs = new Map(steps.map((s) => [s.id, s.needs ?? []]));
  const seen = new Set<string>();
  const walk = (id: string): boolean => {
    if (id === to) return true;
    if (seen.has(id)) return false;
    seen.add(id);
    return (needs.get(id) ?? []).some(walk);
  };
  return from === to || walk(from);
}

/** Problems with a definition that the server would refuse, so Save can say them before asking. Empty when valid. */
export function problems(d: WorkflowDefinition): string[] {
  const out: string[] = [];
  if (!d.steps.length) out.push("Add a first step.");
  const ids = new Set<string>();
  for (const s of d.steps) {
    if (!/^[a-zA-Z0-9_-]{1,40}$/.test(s.id)) {
      out.push(`Step “${s.id}”: use letters, digits, - and _.`);
    }
    if (ids.has(s.id)) out.push(`Two steps are called “${s.id}”.`);
    ids.add(s.id);
    if (s.kind === "agent" && !s.agent_id) out.push(`Step ${s.id}: choose an agent.`);
    if (s.kind === "approval" && !s.message.trim()) out.push(`Step ${s.id}: write an approval prompt.`);
  }
  return out;
}

export const runLabel: Record<string, string> = {
  running: "Running",
  succeeded: "Succeeded",
  failed: "Failed",
  cancelled: "Cancelled",
};

export const isLive = (state: string) => state === "running";
