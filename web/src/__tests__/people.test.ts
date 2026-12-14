import { describe, expect, it } from "vitest";
import { initials } from "@/src/components/PersonAvatar";
import { memberName } from "@/src/lib/people";

describe("a person's initials", () => {
  it.each([
    ["Ana Admin", "AA"],
    ["Maria del Carmen Ruiz", "MR"],
    ["ana", "AN"],
    ["ana.berg@example.test", "AB"],
    ["", "?"],
  ])("of %j are %j", (name, letters) => expect(initials(name)).toBe(letters));
});

describe("what a member is called", () => {
  it("is their name, then their address, and says so when neither is known", () => {
    expect(memberName({ name: "Ana", email: "ana@example.test" })).toBe("Ana");
    expect(memberName({ name: "", email: "ana@example.test" })).toBe("ana@example.test");
    expect(memberName({ name: "", email: "" })).toBe("Has not signed in yet");
  });
});
