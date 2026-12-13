import { describe, it, expect } from "vitest";
import { selection, toggleTool } from "@/src/components/deployments/access";
import { examples } from "@/src/components/deployments/examples";
import type { Proposal } from "@/src/components/deployments/api";

const proposal: Proposal = {
  version: 4,
  tools: [
    { name: "orders", offered: true, asks: true },
    { name: "search", offered: true, asks: false },
    { name: "unavailable", offered: false, asks: true },
  ],
  skills: ["returns"],
  knowledge: ["shared"],
  connections: { shop: ["catalog"] },
};

describe("deployment approval", () => {
  it("reopens an approved version without widening its access", () => {
    const saved = { version: 4, tools: ["orders"], no_ask: ["orders"] };
    const current = selection(proposal, saved);
    expect(current).toEqual({ ...saved, skills: [], knowledge: [], connections: { shop: [] } });
    expect(toggleTool(current, "orders").no_ask).toEqual([]);
  });
  it("starts a new version with offered tools and no confirmation exceptions", () => {
    const next = selection(proposal, { version: 3, tools: ["orders"], no_ask: ["orders"] });
    expect(next.tools).toEqual(["orders", "search"]);
    expect(next.no_ask).toEqual([]);
  });
  it("keeps customer identity and deployment credentials in the server examples", () => {
    const url = "https://server.test/api/v1/ag-ui/dep_preview";
    const code = examples(url);
    for (const sample of [code.curl, code.Python]) {
      expect(sample).toContain(url);
      expect(sample).toContain("Loamz-User");
      expect(sample).toContain("LOAMZ_KEY");
    }
    expect(code.React).toContain("/api/assistant");
    expect(code.React).not.toMatch(/Loamz-User|LOAMZ_KEY|Authorization|dep_preview/);
  });
});
