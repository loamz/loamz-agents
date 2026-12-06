import { describe, expect, it, vi } from "vitest";
import type { StreamEvent } from "@/src/lib/api";
import { parseStreamEvent, streamThreadMessage } from "@/src/lib/sse";

function sseStream(chunks: string[], dropAfterLast = false): ReadableStream<Uint8Array> {
  const enc = new TextEncoder();
  let i = 0;
  return new ReadableStream({
    pull(controller) {
      if (i < chunks.length) {
        controller.enqueue(enc.encode(chunks[i++]));
        return;
      }
      if (dropAfterLast) {
        controller.error(new Error("network drop"));
      } else {
        controller.close();
      }
    },
  });
}

describe("parseStreamEvent", () => {
  it("parses valid SSE event JSON and numeric id", () => {
    const parsed = parseStreamEvent({
      id: "4",
      event: "message.delta",
      data: JSON.stringify({ type: "message.delta", text: "hello" }),
    });
    expect(parsed).toEqual({
      id: 4,
      event: { type: "message.delta", text: "hello" },
    });
  });

  it("ignores malformed JSON payloads", () => {
    expect(parseStreamEvent({ id: "1", data: "{bad" })).toBeNull();
    expect(parseStreamEvent({ id: "1", data: "" })).toBeNull();
  });
});

describe("streamThreadMessage", () => {
  it("streams events and resumes from after=<lastId> when connection drops", async () => {
    const received: Array<{ ev: StreamEvent; id: number | null }> = [];
    const calls: Array<{ url: string; method: string; lastEventId: string | null }> = [];

    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const headers = new Headers(init?.headers);
      calls.push({ url, method, lastEventId: headers.get("Last-Event-ID") });

      if (calls.length === 1) {
        return new Response(
          sseStream(
            [
              'id: 1\nevent: run.started\ndata: {"type":"run.started","run_id":"run-1","model":"gpt-4o"}\n\n',
              'id: 2\nevent: message.delta\ndata: {"type":"message.delta","text":"Hel"}\n\n',
            ],
            true,
          ),
          { status: 200, headers: { "content-type": "text/event-stream" } },
        );
      }

      return new Response(
        sseStream([
          'id: 3\nevent: tool.started\ndata: {"type":"tool.started","id":"tc-1","name":"sql","arguments":{"q":"select 1"}}\n\n',
          'id: 4\nevent: tool.finished\ndata: {"type":"tool.finished","id":"tc-1","name":"sql","ok":true,"output":"1"}\n\n',
          'id: 5\nevent: message.delta\ndata: {"type":"message.delta","text":"lo"}\n\n',
          'id: 6\nevent: run.completed\ndata: {"type":"run.completed","text":"Hello","input_tokens":10,"output_tokens":5}\n\n',
        ]),
        { status: 200, headers: { "content-type": "text/event-stream" } },
      );
    });

    await streamThreadMessage({
      ws: "ws-1",
      threadId: "th-1",
      text: "Hi",
      token: "tok",
      baseUrl: "http://localhost:8001",
      fetchFn: fetchMock as unknown as typeof fetch,
      retryDelayMs: 0,
      onEvent(ev, id) {
        received.push({ ev, id });
      },
    });

    expect(calls).toHaveLength(2);
    expect(calls[0]).toEqual({
      url: "http://localhost:8001/api/v1/workspaces/ws-1/threads/th-1/messages",
      method: "POST",
      lastEventId: null,
    });
    expect(calls[1]).toEqual({
      url: "http://localhost:8001/api/v1/workspaces/ws-1/threads/th-1/runs/run-1/events?after=2",
      method: "GET",
      lastEventId: "2",
    });

    expect(received.map((r) => r.ev.type)).toEqual([
      "run.started",
      "message.delta",
      "tool.started",
      "tool.finished",
      "message.delta",
      "run.completed",
    ]);
    expect(received.map((r) => r.id)).toEqual([1, 2, 3, 4, 5, 6]);
  });

  it("stops on run.failed without retrying", async () => {
    const received: StreamEvent[] = [];
    const fetchMock = vi.fn(async () =>
      new Response(
        sseStream([
          'id: 1\ndata: {"type":"run.started","run_id":"run-2","model":"gpt-4o"}\n\n',
          'id: 2\ndata: {"type":"run.failed","reason":"stopped"}\n\n',
        ]),
        { status: 200, headers: { "content-type": "text/event-stream" } },
      ),
    );

    await streamThreadMessage({
      ws: "ws-1",
      threadId: "th-1",
      text: "Hi",
      token: "tok",
      baseUrl: "http://localhost:8001",
      fetchFn: fetchMock as unknown as typeof fetch,
      retryDelayMs: 0,
      onEvent(ev) {
        received.push(ev);
      },
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(received).toEqual([
      { type: "run.started", run_id: "run-2", model: "gpt-4o" },
      { type: "run.failed", reason: "stopped" },
    ]);
  });

  it("says which token limit is used up on 429", async () => {
    const fetchMock = vi.fn(async () =>
      new Response(JSON.stringify({ title: "Too Many Requests", detail: "the workspace has used its 7-day token limit" }), {
        status: 429,
        headers: { "content-type": "application/problem+json" },
      }),
    );

    await expect(
      streamThreadMessage({
        ws: "ws-1",
        threadId: "th-1",
        text: "Hi",
        token: "tok",
        baseUrl: "http://localhost:8001",
        fetchFn: fetchMock as unknown as typeof fetch,
        onEvent() {},
      }),
    ).rejects.toThrow(/7-day token limit/);
  });
});
