import { describe, expect, it } from "vitest";
import type { Step } from "../lib/api";
import { addDraft, removeDraft, toDrafts, toSteps } from "../lib/steps";

const approval = (id: string, needs: string[] = []): Step => ({ id, kind: "approval", message: "ok?", needs });

describe("workflow step drafts", () => {
  it("keeps what a step needs when the needed step is renamed, even through another step's id", () => {
    const drafts = toDrafts([approval("a"), approval("ab"), approval("c", ["a"])]);
    for (const id of ["ab", "abc"]) drafts[0] = { ...drafts[0], step: { ...drafts[0].step, id } };
    expect(toSteps(drafts)[2].needs).toEqual(["abc"]);
  });

  it("never gives a new step an id already in use", () => {
    const first = addDraft(addDraft([], approval("")), approval(""));
    const next = addDraft(removeDraft(first, first[0].key), approval(""));
    expect(toSteps(next).map((s) => s.id)).toEqual(["step_2", "step_3"]);
    expect(toSteps(next)[0].needs).toEqual([]);
    expect(toSteps(next)[1].needs).toEqual(["step_2"]);
  });
});
