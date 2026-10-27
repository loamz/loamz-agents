import { describe as suite, expect, it } from "vitest";
import type { NotificationItem } from "./api";

suite("sorting helpers", () => {
  it("sorts notifications newest first", () => {
    const list: NotificationItem[] = [
      { id: "1", title: "Older", body: "b", read: false, created_at: 1000 },
      { id: "2", title: "Newest", body: "b", read: false, created_at: 3000 },
      { id: "3", title: "Middle", body: "b", read: true, created_at: 2000 },
    ];
    const sorted = [...list].sort((a, b) => {
      const ta = typeof a.created_at === "number" ? a.created_at : new Date(a.created_at).getTime();
      const tb = typeof b.created_at === "number" ? b.created_at : new Date(b.created_at).getTime();
      return tb - ta;
    });
    expect(sorted.map((s) => s.id)).toEqual(["2", "3", "1"]);
  });

  it("handles ISO string timestamps correctly", () => {
    const list: NotificationItem[] = [
      { id: "1", title: "Older", body: "b", read: false, created_at: "2026-10-27T10:00:00Z" },
      { id: "2", title: "Newest", body: "b", read: false, created_at: "2026-10-27T12:00:00Z" },
      { id: "3", title: "Middle", body: "b", read: true, created_at: "2026-10-27T11:00:00Z" },
    ];
    const sorted = [...list].sort((a, b) => {
      const ta = typeof a.created_at === "number" ? a.created_at : new Date(a.created_at).getTime();
      const tb = typeof b.created_at === "number" ? b.created_at : new Date(b.created_at).getTime();
      return tb - ta;
    });
    expect(sorted.map((s) => s.id)).toEqual(["2", "3", "1"]);
  });
});
