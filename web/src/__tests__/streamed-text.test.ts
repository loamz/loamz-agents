import { describe, expect, it } from "vitest";
import { revealed } from "@/src/components/chat/StreamedText";

describe("revealed", () => {
  it("writes a batch out in small steps and finishes it in under a second", () => {
    let shown = 0;
    let steps = 0;
    while (shown < 240) {
      const next = revealed(shown, 240);
      expect(next - shown).toBeLessThanOrEqual(30);
      shown = next;
      steps += 1;
    }
    expect(shown).toBe(240);
    expect(steps).toBeGreaterThan(8);
    expect(steps).toBeLessThan(33);
  });
});
