import { useCallback, useMemo, useState } from "react";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Code2, Plus, Save, UploadCloud } from "lucide-react";
import { Button, Input, Menu, MenuContent, MenuItem, MenuTrigger, Segmented, Textarea } from "@/src/design";
import type { AgentView, Step, WorkflowDefinition } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { StepPanel } from "./StepPanel";
import { WorkflowGraph, kindIcon } from "./WorkflowGraph";
import { newStep, problems, removeStep, renameStep, STEP_KINDS, type StepKind } from "./model";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export function WorkflowEditor({
  name,
  onNameChange,
  nameEditable,
  initial,
  submitLabel,
  submitting,
  onSubmit,
  onCancel,
  onPublish,
  readOnly = false,
  agents: providedAgents,
}: {
  name: string;
  onNameChange?: (name: string) => void;
  nameEditable: boolean;
  initial: WorkflowDefinition;
  submitLabel: string;
  submitting: boolean;
  onSubmit: (definition: WorkflowDefinition) => Promise<void> | void;
  onCancel?: () => void;
  onPublish?: () => Promise<void> | void;
  readOnly?: boolean;
  agents?: AgentView[];
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [fetchedAgents, setFetchedAgents] = useState<AgentView[]>([]);
  const agents = providedAgents ?? fetchedAgents;

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } });
      if (isCurrent()) setFetchedAgents(requireData(result, "Could not load agents").items);
    },
    [api, workspace],
  );
  const { error: loadError, reload: load } = useWorkspaceLoad(!!api && !providedAgents, read);
  const [draft, setDraft] = useState<WorkflowDefinition>(initial);
  const [selected, setSelected] = useState<string | null>(initial.steps[0]?.id ?? null);
  const [view, setView] = useState<"graph" | "code">("graph");
  const [code, setCode] = useState("");
  const [codeError, setCodeError] = useState("");

  const dirty = !same(draft, initial);
  const step = draft.steps.find((s) => s.id === selected) ?? null;
  const mine = useMemo(() => problems(draft), [draft]);
  const agentNames = useMemo(() => Object.fromEntries(agents.map((a) => [a.id, a.name])), [agents]);

  const add = (kind: StepKind, after: string | null) => {
    if (readOnly) return;
    const made = newStep(draft.steps, kind, after, agents[0]?.id ?? "");
    setDraft((d) => ({ ...d, steps: [...d.steps, made] }));
    setSelected(made.id);
    setView("graph");
  };

  const openCode = () => {
    setCode(JSON.stringify(draft, null, 2));
    setCodeError("");
    setView("code");
  };

  const fromCode = (text: string) => {
    setCode(text);
    try {
      const parsed = JSON.parse(text) as WorkflowDefinition;
      if (!Array.isArray(parsed.steps)) throw new Error("It needs a list of steps.");
      setDraft({
        steps: parsed.steps.map((s) => ({ ...s, needs: s.needs ?? [] })),
      });
      setCodeError("");
    } catch (e) {
      setCodeError(e instanceof Error ? e.message : "Not valid JSON.");
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!readOnly) void onSubmit(draft);
  };
  if (loadError) return <LoadError message={loadError} retry={load} />;

  return (
    <form onSubmit={handleSubmit} className="space-y-3">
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

      <div className="flex flex-wrap items-center gap-2">
        {!readOnly && (
          <Menu>
            <MenuTrigger asChild>
              <Button type="button" variant="secondary">
                <Plus />
                <span>Add step</span>
              </Button>
            </MenuTrigger>
            <MenuContent align="start">
              {STEP_KINDS.map((k) => {
                const Icon = kindIcon[k.kind];
                return (
                  <MenuItem
                    key={k.kind}
                    onSelect={() => add(k.kind, selected ?? draft.steps[draft.steps.length - 1]?.id ?? null)}
                  >
                    <Icon className="mr-2 size-4" />
                    <span>{k.label}</span>
                    <span className="ml-3 text-xs text-muted">{k.blurb}</span>
                  </MenuItem>
                );
              })}
            </MenuContent>
          </Menu>
        )}

        <Segmented
          label="View"
          value={view}
          onChange={(v) => (v === "code" ? openCode() : setView("graph"))}
          options={[
            { value: "graph", label: "Graph" },
            { value: "code", label: "Code" },
          ]}
        />

        <span className="flex-1" />

        {!readOnly && (
          <>
            {dirty && <span className="text-xs text-muted">Unsaved changes</span>}
            {onCancel && (
              <Button type="button" variant="ghost" onClick={onCancel}>
                Cancel
              </Button>
            )}
            <Button
              type="submit"
              variant={onPublish ? "secondary" : "primary"}
              disabled={
                submitting ||
                mine.length > 0 ||
                !!codeError ||
                (nameEditable && !name.trim()) ||
                (!nameEditable && !dirty)
              }
              title={mine[0]}
            >
              <Save />
              <span>{submitting ? "Saving…" : submitLabel}</span>
            </Button>
            {onPublish && (
              <Button
                type="button"
                variant="primary"
                disabled={submitting || mine.length > 0 || !!codeError}
                title={mine[0] ?? "Publish the latest version for the workspace"}
                onClick={() =>
                  void (async () => {
                    if (dirty) await onSubmit(draft);
                    await onPublish();
                  })()
                }
              >
                <UploadCloud />
                <span>Publish</span>
              </Button>
            )}
          </>
        )}
      </div>

      {!readOnly && dirty && mine.length > 0 && (
        <ul
          className="space-y-0.5 rounded-md border border-danger/40 bg-danger/5 px-3 py-2 text-xs text-danger"
          role="alert"
        >
          {mine.map((err) => (
            <li key={err}>{err}</li>
          ))}
        </ul>
      )}

      {view === "code" ? (
        <div className="space-y-1">
          <Textarea
            value={code}
            rows={20}
            spellCheck={false}
            readOnly={readOnly}
            className="font-mono text-xs"
            onChange={(e) => fromCode(e.target.value)}
          />
          {codeError ? (
            <p className="text-xs text-danger">
              <Code2 className="mr-1 inline size-3" />
              {codeError}
            </p>
          ) : (
            <p className="text-2xs text-muted">The same definition as the graph. It saves the same way.</p>
          )}
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
          <WorkflowGraph
            steps={draft.steps}
            agents={agentNames}
            selected={selected}
            onSelect={setSelected}
            onAddAfter={readOnly ? undefined : (id) => add("agent", id)}
          />
          <aside className="rounded-lg border border-border bg-card p-4">
            {step ? (
              <StepPanel
                key={step.id}
                definition={draft}
                step={step}
                agents={agents}
                readOnly={readOnly}
                onChange={(updated: Step) =>
                  setDraft((d) => ({
                    ...d,
                    steps: d.steps.map((x) => (x.id === updated.id ? updated : x)),
                  }))
                }
                onRename={(to) => {
                  setDraft((d) => renameStep(d, step.id, to));
                  setSelected(to);
                }}
                onRemove={() => {
                  setDraft((d) => removeStep(d, step.id));
                  setSelected(null);
                }}
              />
            ) : (
              <p className="text-xs text-muted">Select a step in the graph to inspect or edit it.</p>
            )}
          </aside>
        </div>
      )}
    </form>
  );
}
