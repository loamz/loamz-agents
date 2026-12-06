import { describe, expect, it } from "vitest";
import type { Step, WorkflowDefinition } from "@/src/lib/api";
import { layout, newStep, problems, removeStep, renameStep, summary, wouldLoop } from "@/src/components/workflows/model";

const agentStep = (id: string, needs: string[] = [], extra: Partial<Extract<Step, { kind: "agent" }>> = {}): Step => ({
  id,
  kind: "agent",
  agent_id: "a1",
  prompt: "Do work",
  needs,
  ...extra,
});

describe("layout", () => {
  it("puts a step one column right of the deepest step it needs", () => {
    const { columns } = layout([
      agentStep("a"),
      agentStep("b", ["a"]),
      agentStep("c", ["a"]),
      agentStep("d", ["b", "c"]),
    ]);
    expect(columns).toEqual([["a"], ["b", "c"], ["d"]]);
  });

  it("does not hang on a cycle", () => {
    expect(layout([agentStep("a", ["b"]), agentStep("b", ["a"])]).columns.flat().sort()).toEqual(["a", "b"]);
  });
});

describe("editing", () => {
  const d: WorkflowDefinition = {
    steps: [
      agentStep("a"),
      agentStep("b", ["a"]),
      agentStep("c", ["b"], { prompt: "Summarize {{ steps.b.output }}" }),
    ],
  };

  it("takes a step out and joins what followed it to what it followed", () => {
    expect(removeStep(d, "b").steps.map((s) => [s.id, s.needs])).toEqual([
      ["a", []],
      ["c", ["a"]],
    ]);
  });

  it("renames a step everywhere, template references included", () => {
    const r = renameStep(d, "b", "ask");
    expect(r.steps.map((s) => s.id)).toEqual(["a", "ask", "c"]);
    expect(r.steps[2]?.needs).toEqual(["ask"]);
    expect((r.steps[2] as Extract<Step, { kind: "agent" }>).prompt).toBe("Summarize {{ steps.ask.output }}");
  });

  it("sees a loop before it is drawn", () => {
    expect(wouldLoop(d.steps, "a", "c")).toBe(false);
    expect(wouldLoop(d.steps, "c", "a")).toBe(true);
    expect(wouldLoop(d.steps, "a", "a")).toBe(true);
  });

  it("gives a new step a free name", () => {
    expect(newStep(d.steps, "approval", "c").id).toBe("approval");
    expect(newStep([{ id: "approval", kind: "approval", message: "Ok?", needs: [] }], "approval", null).id).toBe(
      "approval-2",
    );
  });
});

describe("summary", () => {
  it("summarizes an agent step with its name", () => {
    expect(summary({ id: "x", kind: "agent", needs: [], agent_id: "a1", prompt: "Hello" }, { a1: "Analyst" })).toBe(
      "Analyst: Hello",
    );
  });

  it("summarizes an approval step with its message", () => {
    expect(summary({ id: "gate", kind: "approval", needs: [], message: "Ship it?" })).toBe("Ship it?");
  });
});

describe("problems", () => {
  it("names what the server would refuse", () => {
    expect(problems({ steps: [] })).toEqual(["Add a first step."]);
    expect(
      problems({
        steps: [
          { id: "a", kind: "agent", needs: [], agent_id: "", prompt: "Hi" },
          { id: "Bad id", kind: "approval", needs: [], message: "Ok?" },
        ],
      }),
    ).toHaveLength(2);
    expect(problems({ steps: [agentStep("a")] })).toEqual([]);
  });
});
