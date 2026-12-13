import { describe, expect, it } from "vitest";
import createClient from "openapi-fetch";
import type { paths } from "@/src/lib/api-types";
import { openTestChat } from "@/src/components/agents/testChat";

function capture(items: { id: string; version: number }[]) {
  const api = createClient<paths>({ baseUrl: "http://localhost" });
  const writes: unknown[] = [];
  api.use({
    async onRequest({ request }) {
      const url = new URL(request.url);
      if (request.method === "GET") {
        expect(url.searchParams.get("testing")).toBe("true");
        expect(url.searchParams.get("agent_id")).toBe("agent");
        return Response.json({ items });
      }
      writes.push([request.method, url.pathname, await request.json()]);
      return request.method === "POST" ? Response.json({ id: "new" }) : new Response(null, { status: 204 });
    },
  });
  return { api, writes };
}

describe("test chats", () => {
  it("starts on the requested draft when no test exists", async () => {
    const { api, writes } = capture([]);
    expect(await openTestChat(api, "ws", "agent", 4, () => true)).toBe("new");
    expect(writes).toEqual([["POST", "/api/v1/workspaces/ws/sessions", { agent_id: "agent", version: 4 }]]);
  });
  it("retargets the newest test after saving a version", async () => {
    const { api, writes } = capture([
      { id: "latest", version: 3 },
      { id: "old", version: 4 },
    ]);
    expect(await openTestChat(api, "ws", "agent", 4, () => true)).toBe("latest");
    expect(writes).toEqual([["PATCH", "/api/v1/workspaces/ws/sessions/latest", { version: 4 }]]);
  });
  it("never writes after leaving or when the current version already matches", async () => {
    const { api, writes } = capture([{ id: "test", version: 4 }]);
    await openTestChat(api, "ws", "agent", 5, () => false);
    expect(await openTestChat(api, "ws", "agent", 4, () => true)).toBe("test");
    expect(writes).toEqual([]);
  });
});
