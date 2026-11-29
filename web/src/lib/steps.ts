// Editor state for workflow steps. `needs` hold each step's stable key, not its id, so renaming a step cannot lose or
// cross wires while the new id is being typed.
import type { Step } from "./api";

export interface DraftStep {
  key: string;
  step: Step;
}

let made = 0;
const newKey = () => `k${++made}`;

export function toDrafts(steps: readonly Step[]): DraftStep[] {
  const drafts = steps.map((step) => ({ key: newKey(), step }));
  const keys = new Map(drafts.map((d) => [d.step.id, d.key]));
  return drafts.map((d) => ({ key: d.key, step: { ...d.step, needs: (d.step.needs ?? []).map((id) => keys.get(id) ?? id) } }));
}

export function toSteps(drafts: readonly DraftStep[]): Step[] {
  const ids = new Map(drafts.map((d) => [d.key, d.step.id]));
  return drafts.map((d) => ({ ...d.step, needs: (d.step.needs ?? []).map((key) => ids.get(key) ?? key) }));
}

export function addDraft(drafts: readonly DraftStep[], step: Step): DraftStep[] {
  const taken = new Set(drafts.map((d) => d.step.id));
  let n = drafts.length + 1;
  while (taken.has(`step_${n}`)) n += 1;
  const last = drafts[drafts.length - 1];
  return [...drafts, { key: newKey(), step: { ...step, id: `step_${n}`, needs: last ? [last.key] : [] } }];
}

export function removeDraft(drafts: readonly DraftStep[], key: string): DraftStep[] {
  return drafts
    .filter((d) => d.key !== key)
    .map((d) => ({ key: d.key, step: { ...d.step, needs: (d.step.needs ?? []).filter((n) => n !== key) } }));
}
