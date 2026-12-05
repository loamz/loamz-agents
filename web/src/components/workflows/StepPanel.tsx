"use client";

import { Trash2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, Checkbox, Input, Select, Textarea } from "@/src/design";
import type { Step, WorkflowDefinition } from "@/src/lib/api";
import { STEP_KINDS, wouldLoop } from "./model";
import { kindIcon } from "./WorkflowGraph";

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block space-y-1">
      <span className="text-xs font-medium text-foreground/80">{label}</span>
      {children}
      {hint && <span className="block text-2xs text-muted">{hint}</span>}
    </label>
  );
}

/** The form of the selected step, at the right of the graph. Every change goes straight into the draft; nothing is saved until Save. */
export function StepPanel({
  definition,
  step,
  agents,
  readOnly = false,
  onChange,
  onRename,
  onRemove,
}: {
  definition: WorkflowDefinition;
  step: Step;
  agents: { id: string; name: string }[];
  readOnly?: boolean;
  onChange: (s: Step) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
}) {
  const [id, setId] = useState(step.id);

  const Icon = kindIcon[step.kind];
  const others = definition.steps.filter((s) => s.id !== step.id);
  const idTaken = id !== step.id && definition.steps.some((s) => s.id === id);
  const needs = step.needs ?? [];

  const set = (patch: Partial<Step>) => onChange({ ...step, ...patch } as Step);

  const meta = STEP_KINDS.find((k) => k.kind === step.kind);

  return (
    <fieldset disabled={readOnly} className="space-y-4">
      <div className="flex items-center gap-2">
        <span className="flex size-8 items-center justify-center rounded-md bg-badge">
          <Icon className="size-4" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="text-sm font-semibold">{meta?.label} step</p>
          <p className="text-xs text-muted">{meta?.blurb}</p>
        </div>
        {!readOnly && (
          <Button
            type="button"
            variant="danger"
            size="icon-sm"
            aria-label={`Remove ${step.id}`}
            title="Remove this step"
            onClick={onRemove}
          >
            <Trash2 />
          </Button>
        )}
      </div>

      <Field
        label="Name"
        hint={
          idTaken
            ? "Another step has this name."
            : "Letters, digits, - and _. Later steps refer to its output by it."
        }
      >
        <Input
          value={id}
          aria-invalid={idTaken}
          className="font-mono"
          onChange={(e) => setId(e.target.value)}
          onBlur={() => (id && !idTaken && id !== step.id ? onRename(id) : setId(step.id))}
        />
      </Field>

      {step.kind === "agent" ? (
        <>
          <Field
            label="Agent"
            hint={agents.length ? undefined : "You have no agent in this workspace yet: make one under Agents."}
          >
            <Select
              value={step.agent_id}
              onValueChange={(agent_id) => set({ agent_id })}
              options={
                agents.length > 0
                  ? agents.map((a) => ({ value: a.id, label: a.name }))
                  : [{ value: step.agent_id || "", label: step.agent_id || "No agents" }]
              }
              placeholder="Choose an agent"
            />
          </Field>
          <Field
            label="What to ask it"
            hint="Use {{ input.x }} or {{ steps.<id>.output }} to bring in a value."
          >
            <Textarea
              value={step.prompt}
              rows={5}
              onChange={(e) => set({ prompt: e.target.value })}
            />
          </Field>
        </>
      ) : (
        <Field label="Approval prompt" hint="Shown to the person deciding this step.">
          <Input
            value={step.message}
            onChange={(e) => set({ message: e.target.value })}
          />
        </Field>
      )}

      <fieldset className="space-y-1.5">
        <legend className="text-xs font-medium text-foreground/80">Runs after</legend>
        {others.length === 0 ? (
          <p className="text-xs text-muted">Nothing: it starts at once.</p>
        ) : (
          others
            .filter((o) => !wouldLoop(definition.steps, o.id, step.id) || needs.includes(o.id))
            .map((o) => (
              <Checkbox
                key={o.id}
                label={<span className="font-mono text-xs">{o.id}</span>}
                checked={needs.includes(o.id)}
                onChange={(e) =>
                  set({
                    needs: e.target.checked
                      ? [...needs.filter((c) => c !== o.id), o.id]
                      : needs.filter((c) => c !== o.id),
                  })
                }
              />
            ))
        )}
      </fieldset>
    </fieldset>
  );
}
