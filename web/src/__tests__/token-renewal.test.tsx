import { act, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

const token = (n: number) => `h.${btoa(JSON.stringify({ sub: "ana", n }))}.s`;

vi.hoisted(() => {
  vi.stubEnv("VITE_AGENTS_API", "http://agents.test");
});
vi.mock("@/src/lib/theme", () => ({ startTheme: () => () => {} }));
vi.mock("@/src/lib/oidc", () => ({
  finishSignIn: async () => ({ accessToken: token(1), expiresIn: 300, refreshToken: "r", idToken: null }),
  renew: async () => ({ accessToken: token(2), expiresIn: 300, refreshToken: "r", idToken: null }),
  beginSignIn: vi.fn(),
  endSignIn: vi.fn(),
}));

describe("renewing the sign-in", () => {
  it("leaves the screen as it is, and later requests carry the new token", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const sent: (string | null)[] = [];
    vi.stubGlobal("fetch", async (request: Request) => {
      sent.push(request.headers.get("Authorization"));
      const path = new URL(request.url).pathname;
      const body = path.endsWith("/me") ? { subject: "ana", name: "Ana", may_create_workspaces: false } : { items: [] };
      return new Response(JSON.stringify(body), { headers: { "Content-Type": "application/json" } });
    });
    vi.useFakeTimers();
    const { AuthProvider, useAuth, useAgentsApi } = await import("@/src/lib/auth");

    const ready: boolean[] = [];
    const clients = new Set<unknown>();
    let api: ReturnType<typeof useAgentsApi> = null;
    function Screen() {
      const { serverMe, workspaceReady } = useAuth();
      const client = useAgentsApi();
      useEffect(() => {
        api = client;
        if (client) clients.add(client);
        if (serverMe) ready.push(workspaceReady);
      });
      return null;
    }
    const screen = createRoot(document.createElement("div"));
    await act(async () => screen.render(<AuthProvider><Screen /></AuthProvider>));
    await act(() => vi.advanceTimersByTimeAsync(100));
    await act(() => vi.advanceTimersByTimeAsync(271_000));
    await api!.GET("/api/v1/me");

    expect(ready.length).toBeGreaterThan(0);
    expect(ready).not.toContain(false);
    expect(clients.size).toBe(1);
    expect(sent.at(-1)).toBe(`Bearer ${token(2)}`);
    await act(async () => screen.unmount());
    vi.useRealTimers();
  });
});
