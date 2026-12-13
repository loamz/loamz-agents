import { describe, expect, it, vi } from "vitest";
import type { createAgentsClient } from "@/src/lib/api";
import { pickWorkspace, workspaceMeantByHost } from "@/src/lib/workspaceSelection";

const mine = [{ id: "ws-1" }, { id: "ws-2" }];

describe("the workspace on the screen", () => {
  it("is the one chosen before, as long as it is still there", () => {
    expect(pickWorkspace("ws-2", mine)).toBe("ws-2");
    expect(pickWorkspace("ws-deleted", mine)).toBe("ws-1");
    expect(pickWorkspace("", mine)).toBe("ws-1");
    expect(pickWorkspace("ws-1", [])).toBeNull();
  });
});

describe("the workspace that the page around this one means", () => {
  const server = (connected: { id: string }[]) => {
    const GET = vi.fn(async () => ({ data: { items: connected } }));
    return { GET, api: { GET } as unknown as ReturnType<typeof createAgentsClient> };
  };

  it("is ours when it is named by our id", async () => {
    const { api, GET } = server([]);
    expect(await workspaceMeantByHost(api, "ws-2", mine)).toBe("ws-2");
    expect(GET).not.toHaveBeenCalled();
  });

  it("is the one connected to a workspace of Loamz Data, and never just any other", async () => {
    expect(await workspaceMeantByHost(server([{ id: "ws-1" }]).api, "data-7", mine)).toBe("ws-1");
    expect(await workspaceMeantByHost(server([]).api, "data-7", mine)).toBeNull();
  });
});
