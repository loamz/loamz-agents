import { describe, expect, it, vi } from "vitest";
import { GoneError, follow } from "@/src/lib/follow";
import { parseStreamEvent, readLive, type Happened } from "@/src/lib/sse";

function stream(...chunks: string[]): Response {
  const bytes = new TextEncoder();
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(bytes.encode(chunk));
      controller.close();
    },
  });
  return new Response(body, { status: 200, headers: { "content-type": "text/event-stream" } });
}

describe("the stream of a conversation", () => {
  it("gives each event with its number and passes over what it cannot read", async () => {
    const data = JSON.stringify({ type: "message.delta", text: "hello" });
    expect(parseStreamEvent({ id: "4", event: "message.delta", data })).toEqual({
      id: 4,
      event: { type: "message.delta", text: "hello" },
    });
    expect(parseStreamEvent({ id: "1", data: "{bad" })).toBeNull();
    expect(parseStreamEvent({ id: "1", data: "" })).toBeNull();
    expect(parseStreamEvent({ data })).toBeNull();
  });

  it("is read from a number on, with the person's token, also when an event comes in pieces", async () => {
    const heard: Happened[] = [];
    const fetchFn = vi.fn<typeof fetch>(async () =>
      stream('id: 8\ndata: {"type":"message.del', 'ta","text":"Hé"}\n\n: still here\n\n', 'id: 9\ndata: {"type":"run.waiting"}\n\n'),
    );
    const signal = new AbortController().signal;
    await readLive({ ws: "w 1", session: "s1", after: 7, token: "tok", signal, fetchFn, onEvent: (h) => heard.push(h) });
    const [url, init] = fetchFn.mock.calls[0];
    expect(String(url)).toMatch(/\/api\/v1\/workspaces\/w%201\/sessions\/s1\/live\?after=7$/);
    expect(new Headers(init?.headers).get("Authorization")).toBe("Bearer tok");
    expect(heard).toEqual([
      { id: 8, event: { type: "message.delta", text: "Hé" } },
      { id: 9, event: { type: "run.waiting" } },
    ]);
  });
});

describe("following a conversation", () => {
  it("reads it again and goes on behind it each time the stream ends or breaks", async () => {
    const leave = new AbortController();
    const from: number[] = [];
    const read = vi.fn(async () => read.mock.calls.length * 10);
    const live = vi.fn(async (after: number) => {
      from.push(after);
      if (from.length === 2) throw new Error("network drop");
      if (from.length === 3) leave.abort();
    });
    await follow({ signal: leave.signal, read, live, busy: () => false, pauseMs: 0 });
    expect(from).toEqual([10, 20, 30]);
  });

  it("looks again when an awaited answer stays quiet, and not otherwise", async () => {
    const leave = new AbortController();
    let waits = false;
    const live = vi.fn(
      (_: number, signal: AbortSignal) =>
        new Promise<void>((_done, fail) => signal.addEventListener("abort", () => fail(new Error("aborted")))),
    );
    const done = follow({ signal: leave.signal, read: async () => 1, live, busy: () => waits, quietMs: 10, pauseMs: 0 });
    await new Promise((r) => setTimeout(r, 60));
    expect(live).toHaveBeenCalledTimes(1);
    waits = true;
    await vi.waitFor(() => expect(live.mock.calls.length).toBeGreaterThan(1));
    leave.abort();
    await done;
  });

  it("gives up on one that is not there", async () => {
    const read = async () => Promise.reject(new GoneError("not found"));
    const signal = new AbortController().signal;
    await expect(follow({ signal, read, live: async () => {}, busy: () => false })).rejects.toThrow("not found");
  });
});
