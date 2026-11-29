"use client";

import { useEffect, useState } from "react";
import { ArrowDown, ArrowUp, Bot, CheckSquare, Plus, Trash2 } from "lucide-react";
import { Badge, Button, Checkbox, Input, Select, Textarea } from "@/src/design";
import type { AgentView, Step, WorkflowDefinition } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { addDraft, removeDraft, toDrafts, toSteps, type DraftStep } from "@/src/lib/steps";

export function WorkflowEditor({
  name,
  onNameChange,
  nameEditable,
  initial,
  submitLabel,
  submitting,
  onSubmit,
  onCancel,
  readOnly = false,
}: {
  name: string;
  onNameChange?: (name: string) => void;
  nameEditable: boolean;
  initial: WorkflowDefinition;
  submitLabel: string;
  submitting: boolean;
  onSubmit: (definition: WorkflowDefinition) => Promise<void> | void;
  onCancel?: () => void;
  readOnly?: boolean;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [drafts, setDrafts] = useState<DraftStep[]>(() => toDrafts(initial.steps));
  const [agents, setAgents] = useState<AgentView[]>([]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/agents", {
        params: { path: { ws: workspace } },
      });
      if (!cancelled && res.data) {
        setAgents(res.data.items);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace]);

  const addStep = (kind: "agent" | "approval") => {
    const step: Step =
      kind === "agent"
        ? { id: "", kind, agent_id: agents[0]?.id ?? "", prompt: "{{ input.task }}", needs: [] }
        : { id: "", kind, message: "Approve to continue?", needs: [] };
    setDrafts((d) => addDraft(d, step));
  };

  const updateStep = (idx: number, patch: Partial<Step>) => {
    setDrafts((prev) => prev.map((d, i) => (i === idx ? { key: d.key, step: { ...d.step, ...patch } as Step } : d)));
  };

  const moveStep = (idx: number, dir: -1 | 1) => {
    const target = idx + dir;
    if (target < 0 || target >= drafts.length) return;
    setDrafts((prev) => {
      const copy = [...prev];
      [copy[idx], copy[target]] = [copy[target], copy[idx]];
      return copy;
    });
  };

  const toggleNeed = (idx: number, key: string, checked: boolean) => {
    const cur = drafts[idx]?.step.needs ?? [];
    updateStep(idx, { needs: checked ? [...cur.filter((x) => x !== key), key] : cur.filter((x) => x !== key) });
  };

  const idOf = (key: string) => drafts.find((d) => d.key === key)?.step.id ?? key;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!readOnly) void onSubmit({ steps: toSteps(drafts) });
  };

  return (
    <form onSubmit={handleSubmit}>
      <fieldset disabled={readOnly} className="space-y-6">
      {nameEditable && (
        <div className="space-y-1.5">
          <label className="block text-xs font-medium text-foreground">Workflow name</label>
          <Input
            value={name}
            onChange={(e) => onNameChange?.(e.target.value)}
            placeholder="e.g. Weekly report"
            required
          />
        </div>
      )}

      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-xs font-semibold uppercase tracking-wide text-muted">
              Steps ({drafts.length})
            </h2>
            <p className="text-2xs text-muted">
              Prompts may use <code className="font-mono">{"{{ input.x }}"}</code> and{" "}
              <code className="font-mono">{"{{ steps.<id>.output }}"}</code>.
            </p>
          </div>
          <div className={readOnly ? "hidden" : "flex items-center gap-2"}>
            <Button type="button" size="sm" variant="secondary" onClick={() => addStep("agent")}>
              <Plus />
              <span>Agent step</span>
            </Button>
            <Button type="button" size="sm" variant="secondary" onClick={() => addStep("approval")}>
              <Plus />
              <span>Approval step</span>
            </Button>
          </div>
        </div>

        {drafts.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-6 text-center text-xs text-muted">
            Add at least one agent or approval step.
          </div>
        ) : (
          <div className="space-y-3">
            {drafts.map(({ key, step }, idx) => {
              const others = drafts.filter((d) => d.key !== key);
              return (
                <div key={key} className="rounded-xl border border-border bg-card p-4 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      {step.kind === "agent" ? (
                        <Bot className="text-accent" />
                      ) : (
                        <CheckSquare className="text-warning" />
                      )}
                      <Badge>{step.kind}</Badge>
                      {(step.needs ?? []).length > 0 && (
                        <div className="flex flex-wrap items-center gap-1">
                          <span className="text-2xs text-muted">after</span>
                          {(step.needs ?? []).map((dep) => (
                            <Badge key={dep} className="font-mono">
                              {idOf(dep)}
                            </Badge>
                          ))}
                        </div>
                      )}
                    </div>
                    <div className="flex items-center gap-1">
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        onClick={() => moveStep(idx, -1)}
                        disabled={idx === 0}
                        aria-label="Move step up"
                      >
                        <ArrowUp />
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        onClick={() => moveStep(idx, 1)}
                        disabled={idx === drafts.length - 1}
                        aria-label="Move step down"
                      >
                        <ArrowDown />
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        onClick={() => setDrafts((d) => removeDraft(d, key))}
                        aria-label="Remove step"
                      >
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                  </div>

                  <div className="grid gap-3 sm:grid-cols-2">
                    <div className="space-y-1">
                      <label className="block text-2xs font-medium text-muted">Step ID</label>
                      <Input
                        value={step.id}
                        onChange={(e) => updateStep(idx, { id: e.target.value })}
                        placeholder="step_1"
                        className="font-mono"
                        required
                      />
                    </div>

                    {step.kind === "agent" && (
                      <div className="space-y-1">
                        <label className="block text-2xs font-medium text-muted">Agent</label>
                        <Select
                          value={step.agent_id}
                          onValueChange={(v) => updateStep(idx, { agent_id: v })}
                          options={
                            agents.length > 0
                              ? agents.map((a) => ({ value: a.id, label: a.name }))
                              : [{ value: step.agent_id || "", label: step.agent_id || "No agents" }]
                          }
                        />
                      </div>
                    )}
                  </div>

                  {step.kind === "agent" ? (
                    <div className="space-y-1">
                      <label className="block text-2xs font-medium text-muted">Prompt</label>
                      <Textarea
                        value={step.prompt}
                        onChange={(e) => updateStep(idx, { prompt: e.target.value })}
                        rows={3}
                        required
                      />
                    </div>
                  ) : (
                    <div className="space-y-1">
                      <label className="block text-2xs font-medium text-muted">
                        Approval prompt
                      </label>
                      <Input
                        value={step.message}
                        onChange={(e) => updateStep(idx, { message: e.target.value })}
                        required
                      />
                    </div>
                  )}

                  {others.length > 0 && (
                    <div className="space-y-1">
                      <div className="text-2xs font-medium text-muted">Runs after</div>
                      <div className="flex flex-wrap gap-3">
                        {others.map((other) => (
                          <Checkbox
                            key={other.key}
                            checked={(step.needs ?? []).includes(other.key)}
                            onChange={(e) => toggleNeed(idx, other.key, e.target.checked)}
                            label={<span className="font-mono text-2xs">{other.step.id}</span>}
                          />
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      <div className={readOnly ? "hidden" : "flex items-center justify-end gap-2 border-t border-border pt-4"}>
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        )}
        <Button
          type="submit"
          disabled={submitting || drafts.length === 0 || (nameEditable && !name.trim())}
        >
          {submitting ? "Saving…" : submitLabel}
        </Button>
      </div>
      </fieldset>
    </form>
  );
}
