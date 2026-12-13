import { describe, expect, it } from "vitest";
import type { MessageView, SessionDetail, StreamEvent } from "@/src/lib/api";
import { conversation } from "@/src/components/chat/conversation";

const say = (id: string, role: string, text: string, unread = false): MessageView => ({
  id,
  role,
  text,
  calls: [],
  files: [],
  failed: false,
  unread,
  created_ms: 1,
});

const read = (state: SessionDetail["state"], live: number, ...messages: MessageView[]): SessionDetail => ({
  id: "s1",
  kind: "chat",
  title: "t",
  agent_id: "",
  created_ms: 1,
  updated_ms: 1,
  state,
  failure: null,
  asks: [],
  messages,
  live,
});

/** The conversation as it was read, and these events with the numbers from 101 on. */
const then = (detail: SessionDetail, ...events: StreamEvent[]) =>
  conversation(
    detail,
    events.map((event, n) => ({ id: 101 + n, event })),
  );

const took = (id: string, text: string): StreamEvent => ({
  type: "message.taken",
  id,
  cause: "message",
  text,
  files: [],
  created_ms: 1,
});
const started: StreamEvent = { type: "run.started", run_id: "r", model: "m" };
const delta = (text: string): StreamEvent => ({ type: "message.delta", text });
const done: StreamEvent = { type: "run.completed", text: "", input_tokens: 1, cached_tokens: 0, output_tokens: 1 };
const texts = (detail: SessionDetail) => detail.messages.map((m) => `${m.role}${m.unread ? "?" : ""}: ${m.text}`);

describe("a conversation as it goes on", () => {
  it("shows an answer as it is written and keeps it when it is done", () => {
    const waits = read("queued", 100, say("m1", "user", "hi", true));
    const tool: StreamEvent = { type: "tool.started", id: "c1", name: "query", arguments: { sql: "select 1" } };
    const half = then(waits, took("m1", "hi"), started, tool, delta("On"));
    expect(texts(half.detail)).toEqual(["user: hi"]);
    expect(half.detail.state).toBe("working");
    expect(half.writing).toEqual({
      text: "On",
      tools: [{ id: "c1", name: "query", arguments: { sql: "select 1" }, status: "running" }],
    });
    const answered: StreamEvent = { type: "tool.finished", id: "c1", name: "query", ok: true, output: "1" };
    const all = then(waits, took("m1", "hi"), started, tool, answered, delta("One"), done);
    expect(texts(all.detail)).toEqual(["user: hi", "assistant: One", "tool: 1"]);
    expect([all.detail.state, all.writing]).toEqual(["idle", null]);
  });

  it("puts what is said meanwhile behind what was written before it was read", () => {
    const now = read("working", 100, say("m1", "user", "hi"), say("m2", "user", "and?", true));
    expect(texts(then(now, delta("One")).detail)).toEqual(["user: hi", "user?: and?"]);
    const next = then(now, delta("One"), took("m2", "and?"), delta("Two"));
    expect(texts(next.detail)).toEqual(["user: hi", "assistant: One", "user: and?"]);
    expect(next.writing?.text).toBe("Two");
  });

  it("does not repeat what was read already", () => {
    const now = read("idle", 103, say("m1", "user", "hi"), say("a1", "assistant", "One"));
    const same = then(now, took("m1", "hi"), started, delta("One"), done);
    expect([texts(same.detail), same.writing, same.detail.state]).toEqual([["user: hi", "assistant: One"], null, "idle"]);
  });

  it("forgets what another server writes again, and says why an answer failed but not that it was stopped", () => {
    const now = read("working", 100, say("m1", "user", "hi"));
    expect(then(now, delta("On"), { type: "message.reset" }, delta("One")).writing?.text).toBe("One");
    const failed = (reason: string) => then(now, delta("On"), { type: "run.failed", reason }).detail;
    expect([failed("too slow").state, failed("too slow").failure]).toEqual(["failed", "too slow"]);
    expect([failed("stopped").state, failed("stopped").failure]).toEqual(["idle", null]);
    expect(texts(failed("stopped"))).toEqual(["user: hi", "assistant: On"]);
  });

  it("goes on waiting when only an old end is told again", () => {
    const next = read("queued", 100, say("m2", "user", "again", true));
    expect(then(next, done).detail.state).toBe("queued");
  });
});
