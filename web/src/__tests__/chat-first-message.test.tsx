import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

const thread = { id: "t1", title: "New conversation", agent_id: "", created_ms: 1, updated_ms: 1 };
/** The server's record of a conversation that was just made: nothing in it yet, and it answers a moment later. */
const api = {
  GET: vi.fn(async (path: string) => {
    await new Promise((done) => setTimeout(done, 5));
    return path.endsWith("/threads/{id}") ? { data: { ...thread, messages: [] } } : { data: { items: [], versions: [] } };
  }),
  POST: vi.fn(async () => ({ data: thread })),
};

vi.mock("@/src/lib/auth", () => ({
  useAuth: () => ({ token: "token", workspace: "w", serverMe: null, me: null }),
  useAgentsApi: () => api,
}));
// The answer has not begun.
vi.mock("@/src/lib/sse", () => ({ streamThreadMessage: () => new Promise<void>(() => {}) }));

import { ChatWorkspace } from "@/src/components/chat/ChatWorkspace";

describe("the first message of a new chat", () => {
  it("stays on screen while the answer is awaited", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    Element.prototype.scrollIntoView = () => {};
    window.history.replaceState(null, "", "/chat/");
    const root = document.body.appendChild(document.createElement("div"));
    const screen = createRoot(root);
    const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 30)));
    await act(async () => screen.render(<ChatWorkspace />));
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
    expect(root.textContent).toContain("Thinking…");
    expect(root.textContent).toContain("hello there");
    await act(async () => screen.unmount());
  });
});
