import { describe, expect, it } from "vitest";
import { resolveWorkspaceSelection } from "@/src/lib/workspaceSelection";

describe("resolveWorkspaceSelection", () => {
  const spaces = [{ id: "ws-1" }, { id: "ws-2" }];

  it("keeps the stored workspace when it still exists", () => {
    expect(resolveWorkspaceSelection("ws-2", spaces)).toEqual({
      workspace: "ws-2",
      staleCleared: false,
    });
  });

  it("forgets a stale workspace id and picks the first available workspace", () => {
    expect(resolveWorkspaceSelection("ws-deleted", spaces)).toEqual({
      workspace: "ws-1",
      staleCleared: true,
    });
  });

  it("picks the first workspace when nothing is stored", () => {
    expect(resolveWorkspaceSelection("", spaces)).toEqual({
      workspace: "ws-1",
      staleCleared: false,
    });
  });

  it("returns null when the user has no workspaces", () => {
    expect(resolveWorkspaceSelection("ws-deleted", [])).toEqual({
      workspace: null,
      staleCleared: true,
    });
    expect(resolveWorkspaceSelection("default", [])).toEqual({
      workspace: null,
      staleCleared: false,
    });
  });
});
