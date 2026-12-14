import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/src/design";
import type { StreamEvent } from "@/src/lib/api";
import type { Happened } from "@/src/lib/sse";

const session = { id: "t1", title: "New conversation", agent_id: "", created_ms: 1, updated_ms: 1 };
/** The server's record of a conversation that was just made: nothing in it yet, and it answers a moment later. */
const empty = { ...session, state: "idle", failure: null, asks: [], messages: [], live: 0 };
const ok = { response: new Response(null, { status: 200 }) };
const api = {
  GET: vi.fn(async (path: string) => {
    await new Promise((done) => setTimeout(done, 5));
    return path.endsWith("/sessions/{id}") ? { data: empty, ...ok } : { data: { items: [], versions: [] }, ...ok };
  }),
  // The server has not said yet that it has the message.
  POST: vi.fn(async (path: string) => (path.endsWith("/messages") ? new Promise(() => {}) : { data: session, ...ok })),
};
const stream: { tell: (happened: Happened) => void } = { tell: () => {} };

vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
vi.mock("@/src/lib/auth", () => ({
  useAuth: () => ({ token: "token", workspace: "w", serverMe: null, me: null }),
  useAgentsApi: () => api,
}));
vi.mock("@/src/lib/sse", () => ({
  readLive: ({ onEvent }: { onEvent: (happened: Happened) => void }) => {
    stream.tell = onEvent;
    return new Promise<void>(() => {});
  },
}));

import { ChatWorkspace } from "@/src/components/chat/ChatWorkspace";

describe("the first message of a new chat", () => {
  it("stays on screen once while it is sent, read and answered", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    Element.prototype.scrollIntoView = () => {};
    window.history.replaceState(null, "", "/chat/");
    const root = document.body.appendChild(document.createElement("div"));
    const screen = createRoot(root);
    const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 30)));
    await act(async () => screen.render(<TooltipProvider><ChatWorkspace /></TooltipProvider>));
    await settle();

    const box = root.querySelector("textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(box, "hello there");
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => {
      box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    await settle();

    expect(window.location.search).toBe("?thread=t1");
    const times = () => root.textContent!.split("hello there").length - 1;
    expect([times(), root.textContent!.includes("Thinking…")]).toEqual([1, true]);

    const taken: StreamEvent = { type: "message.taken", id: "m1", cause: "message", text: "hello there", files: [], created_ms: 1 };
    await act(async () => {
      stream.tell({ id: 1, event: taken });
      stream.tell({ id: 2, event: { type: "run.started", run_id: "r", model: "m" } });
      stream.tell({ id: 3, event: { type: "message.delta", text: "Good morning" } });
    });
    await settle();
    await settle();
    expect([times(), root.textContent!.includes("Thinking…")]).toEqual([1, false]);
    expect(root.textContent).toContain("Good");
    await act(async () => screen.unmount());
  });
});
