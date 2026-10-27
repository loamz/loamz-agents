import { describe, expect, it } from "vitest";
import { mentionSuggestions } from "./directory";
import type { Member } from "../people";
const helper: Member = { account: "agent-1", device: "device-1", kind: "agent", name: "Helper" };

describe("agent mentions", () => {
  it("suggests certified members at the caret and preserves surrounding text", () => {
    expect(mentionSuggestions("Hello @he please", 9, [helper])).toMatchObject({ start: 6, end: 9, matches: [{ handle: "helper" }] });
    expect(mentionSuggestions("@", 1, [helper])?.matches).toHaveLength(1);
    expect(mentionSuggestions("@HELP", 5, [helper])?.matches).toHaveLength(1);
    expect(mentionSuggestions("@helper later", 4, [helper])).toMatchObject({ start: 0, end: 7 });
  });
  it("never suggests agents outside the roster, people, emails or unknown handles", () => {
    expect(mentionSuggestions("@he", 3, [])).toBeNull();
    expect(mentionSuggestions("@he", 3, [{ ...helper, kind: "human" }])).toBeNull();
    expect(mentionSuggestions("a@he", 4, [helper])).toBeNull();
    expect(mentionSuggestions("@other", 6, [helper])).toBeNull();
  });
});
