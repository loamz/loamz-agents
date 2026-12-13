import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const HOST = "http://localhost:5180";
const signIn = { loamz: "agents-token", token: "t1", workspace: "data-1", dark: true };

/** The page around the console: what it was told, and to whom that was addressed. */
const told: { message: unknown; to: string }[] = [];
const parent = { postMessage: (message: unknown, to: string) => told.push({ message, to }) } as unknown as Window;

function hostSays(data: unknown, origin = HOST, source: unknown = parent) {
  window.dispatchEvent(new MessageEvent("message", { data, origin, source: source as Window }));
}

describe("the console in a frame", () => {
  const onSignIn = vi.fn();
  let leave = () => {};

  beforeEach(async () => {
    vi.spyOn(window, "parent", "get").mockReturnValue(parent);
    vi.stubGlobal("fetch", async () => new Response("", { status: 404 }));
    window.history.replaceState(null, "", "/agents/?id=a1");
    const { linkToHost } = await import("@/src/lib/hostFrame");
    leave = linkToHost(onSignIn).leave;
    await vi.waitFor(() => expect(told).toEqual([{ message: { loamz: "agents-ready" }, to: "*" }]));
    told.length = 0;
  });

  afterEach(() => {
    leave();
    told.length = 0;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    onSignIn.mockClear();
  });

  it("takes a sign-in only from the page around it, at an address that may frame it", () => {
    hostSays(signIn, "https://evil.example");
    hostSays(signIn, HOST, window);
    hostSays({ ...signIn, token: "" });
    expect(onSignIn).not.toHaveBeenCalled();
    expect(told).toEqual([]);

    hostSays(signIn);
    expect(onSignIn).toHaveBeenCalledWith({ token: "t1", workspace: "data-1" });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("tells where the person is once it knows the host, and again only when they move", () => {
    hostSays(signIn);
    hostSays(signIn);
    expect(told).toEqual([{ message: { loamz: "agents-place", place: "/agents?id=a1" }, to: HOST }]);

    window.history.pushState(null, "", "/knowledge");
    window.dispatchEvent(new PopStateEvent("popstate"));
    expect(told.at(-1)).toEqual({ message: { loamz: "agents-place", place: "/knowledge" }, to: HOST });
  });

  it("goes where the host asks without an entry in the history, and never to another site", () => {
    const entries = window.history.length;
    hostSays({ loamz: "agents-go", place: "/runs" });
    expect(window.location.pathname, "not before the host has signed in").toBe("/agents/");

    hostSays(signIn);
    hostSays({ loamz: "agents-go", place: "/workflows/run?id=r1" });
    expect(window.location.pathname + window.location.search).toBe("/workflows/run?id=r1");
    for (const elsewhere of ["//evil.example", "/\\evil.example", "https://evil.example", "runs", 7]) {
      hostSays({ loamz: "agents-go", place: elsewhere });
    }
    expect(window.location.pathname + window.location.search).toBe("/workflows/run?id=r1");
    expect(window.history.length).toBe(entries);
  });
});
