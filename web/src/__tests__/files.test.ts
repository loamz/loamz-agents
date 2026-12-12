import { describe, expect, it } from "vitest";
import { freeName } from "@/src/components/chat/ConversationFiles";

describe("freeName", () => {
  it("keeps a name nothing has, and numbers one that is taken", () => {
    expect(freeName("photo.png", new Set())).toBe("photo.png");
    expect(freeName("photo.png", new Set(["photo.png", "photo-2.png"]))).toBe("photo-3.png");
    expect(freeName("notes", new Set(["notes"]))).toBe("notes-2");
  });
});
