"use client";

import { Bot, Plus, ShieldCheck, type LucideIcon } from "lucide-react";
import { useMemo } from "react";
import { cn } from "@/src/design";
import type { Step } from "@/src/lib/api";
import { layout, summary, type StepKind } from "./model";

export const kindIcon: Record<StepKind, LucideIcon> = {
  agent: Bot,
  approval: ShieldCheck,
};

const W = 200;
const H = 60;
const GX = 56;
const GY = 16;

/** How a step stands in a run (`StepView["state"]`). */
export type Mark = "pending" | "running" | "awaiting_approval" | "succeeded" | "failed" | "skipped";

const ring: Record<Mark, string> = {
  pending: "border-border",
  running: "border-accent animate-pulse",
  awaiting_approval: "border-warning",
  succeeded: "border-success/60",
  failed: "border-danger/70",
  skipped: "border-border opacity-60",
};

const dot: Record<Mark, string> = {
  pending: "bg-muted/40",
  running: "bg-accent animate-pulse",
  awaiting_approval: "bg-warning",
  succeeded: "bg-success",
  failed: "bg-danger",
  skipped: "bg-muted/50",
};

const markText: Record<Mark, string> = {
  pending: "Pending",
  running: "Running",
  awaiting_approval: "Waiting for approval",
  succeeded: "Succeeded",
  failed: "Failed",
  skipped: "Skipped",
};

/** The steps of a workflow as columns of cards joined by lines, left to right. One drawing for editing a definition and for watching a run. */
export function WorkflowGraph({
  steps,
  agents,
  selected,
  onSelect,
  onAddAfter,
  marks,
}: {
  steps: readonly Step[];
  agents: Record<string, string>;
  selected: string | null;
  onSelect: (id: string) => void;
  /** Shown as a small + on each card: add a step that comes after this one. Left out when watching a run or read-only. */
  onAddAfter?: (id: string) => void;
  marks?: Record<string, Mark | undefined>;
}) {
  const { columns, pos, width, height } = useMemo(() => {
    const { columns } = layout(steps);
    const pos = new Map<string, { x: number; y: number }>();
    columns.forEach((col, c) => col.forEach((id, r) => pos.set(id, { x: c * (W + GX), y: r * (H + GY) })));
    const tallest = Math.max(1, ...columns.map((c) => c.length));
    return {
      columns,
      pos,
      width: Math.max(1, columns.length) * (W + GX) - GX,
      height: tallest * (H + GY) - GY,
    };
  }, [steps]);

  const byId = new Map(steps.map((s) => [s.id, s]));

  return (
    <div className="overflow-auto rounded-lg border border-border bg-card/40 p-4">
      {steps.length === 0 ? (
        <div className="flex h-24 items-center justify-center text-xs text-muted">
          No steps yet. Add an agent or approval step.
        </div>
      ) : (
        <div className="relative" style={{ width, height }}>
          <svg className="pointer-events-none absolute inset-0" width={width} height={height} aria-hidden>
            {steps.flatMap((s) =>
              (s.needs ?? []).map((n) => {
                const a = pos.get(n);
                const b = pos.get(s.id);
                if (!a || !b) return null;
                const x1 = a.x + W;
                const y1 = a.y + H / 2;
                const x2 = b.x;
                const y2 = b.y + H / 2;
                const mid = (x1 + x2) / 2;
                return (
                  <path
                    key={`${n}>${s.id}`}
                    d={`M${x1},${y1} C${mid},${y1} ${mid},${y2} ${x2},${y2}`}
                    fill="none"
                    className="stroke-border-hover"
                    strokeWidth={1.5}
                  />
                );
              }),
            )}
          </svg>
          {columns.flatMap((col) =>
            col.map((id) => {
              const s = byId.get(id);
              const p = pos.get(id);
              if (!s || !p) return null;
              const Icon = kindIcon[s.kind];
              const mark = marks?.[id];
              return (
                <div key={id} className="absolute" style={{ left: p.x, top: p.y, width: W, height: H }}>
                  <button
                    type="button"
                    onClick={() => onSelect(id)}
                    aria-pressed={selected === id}
                    title={mark ? `${id}: ${markText[mark]}` : id}
                    className={cn(
                      "flex h-full w-full cursor-pointer items-center gap-2.5 rounded-lg border bg-card px-3 text-left transition-colors hover:bg-card-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent",
                      mark ? ring[mark] : "border-border",
                      selected === id && "ring-2 ring-accent",
                    )}
                  >
                    <span className="relative flex size-8 shrink-0 items-center justify-center rounded-md bg-badge text-foreground/80">
                      <Icon className="size-4" />
                      {mark && (
                        <span
                          className={cn("absolute -right-0.5 -top-0.5 size-2.5 rounded-full ring-2 ring-card", dot[mark])}
                        />
                      )}
                    </span>
                    <span className="min-w-0">
                      <span className="block truncate text-sm font-medium text-foreground">{s.id}</span>
                      <span className="block truncate text-xs text-muted">{summary(s, agents)}</span>
                    </span>
                  </button>
                  {onAddAfter && (
                    <button
                      type="button"
                      aria-label={`Add a step after ${id}`}
                      title="Add a step after this one"
                      onClick={() => onAddAfter(id)}
                      className="absolute -right-3 top-1/2 flex size-5 -translate-y-1/2 cursor-pointer items-center justify-center rounded-full border border-border bg-card text-muted hover:border-accent hover:text-accent"
                    >
                      <Plus className="size-3" />
                    </button>
                  )}
                </div>
              );
            }),
          )}
        </div>
      )}
    </div>
  );
}
