import type { MessageView, SessionDetail, StreamEvent } from "@/src/lib/api";
import type { Happened } from "@/src/lib/sse";
import type { ToolStepItem } from "./ToolStep";

/** What the assistant is saying and doing now; it is not in the conversation yet. */
export interface Writing {
  text: string;
  tools: ToolStepItem[];
}

export interface Conversation {
  detail: SessionDetail;
  writing: Writing | null;
}

const NOTHING: Writing = { text: "", tools: [] };

/** What was being written as messages, until the server's own record of them is read. */
function written(writing: Writing | null, count: number): MessageView[] {
  if (!writing || (!writing.text && writing.tools.length === 0)) return [];
  const message = { files: [], calls: [], failed: false, unread: false, created_ms: Date.now() };
  return [
    {
      ...message,
      id: `written-${count}`,
      role: "assistant",
      text: writing.text,
      calls: writing.tools.map(({ id, name, arguments: given }) => ({ id, name, arguments: given })),
    },
    ...writing.tools.map((tool) => ({
      ...message,
      id: `written-${count}-${tool.id}`,
      role: "tool",
      text: tool.output ?? "",
      call_id: tool.id,
      failed: tool.status === "error",
    })),
  ];
}

function taken(at: Conversation, event: Extract<StreamEvent, { type: "message.taken" }>): Conversation {
  const read = at.detail.messages.filter((m) => !m.unread);
  if (read.some((m) => m.id === event.id)) return at;
  const unread = at.detail.messages.filter((m) => m.unread && m.id !== event.id);
  const { id, text, files, created_ms } = event;
  const message: MessageView = { id, role: "user", text, files, calls: [], failed: false, unread: false, created_ms };
  return {
    detail: { ...at.detail, messages: [...read, ...written(at.writing, read.length), message, ...unread] },
    writing: at.writing && NOTHING,
  };
}

/** The end of an answer. It only counts for one that was seen to be under way: the stream may tell of an end that was already read. */
function ended(at: Conversation, state: SessionDetail["state"], failure: string | null): Conversation {
  if (at.detail.state !== "working") return { ...at, writing: null };
  const read = at.detail.messages.filter((m) => !m.unread);
  const unread = at.detail.messages.filter((m) => m.unread);
  return {
    detail: { ...at.detail, state, failure, messages: [...read, ...written(at.writing, read.length), ...unread] },
    writing: null,
  };
}

/** The conversation after one more thing happened. */
function after(at: Conversation, event: StreamEvent): Conversation {
  const now = at.writing ?? NOTHING;
  switch (event.type) {
    case "message.taken":
      return taken(at, event);
    case "run.started":
      return { detail: { ...at.detail, state: "working", failure: null }, writing: NOTHING };
    case "message.delta":
      return { ...at, writing: { ...now, text: now.text + event.text } };
    case "tool.started": {
      const { id, name, arguments: given } = event;
      const tool: ToolStepItem = { id, name, arguments: given, status: "running" };
      return { ...at, writing: { ...now, tools: [...now.tools, tool] } };
    }
    case "tool.finished": {
      const done = (tool: ToolStepItem): ToolStepItem =>
        tool.id === event.id ? { ...tool, status: event.ok ? "done" : "error", output: event.output } : tool;
      return { ...at, writing: { ...now, tools: now.tools.map(done) } };
    }
    case "message.reset":
    case "session.changed":
      return { ...at, writing: at.writing && NOTHING };
    case "run.completed":
      return ended(at, "idle", null);
    case "run.waiting":
      return ended(at, "waiting", null);
    case "run.failed":
      // Who stopped it knows.
      return event.reason === "stopped" ? ended(at, "idle", null) : ended(at, "failed", event.reason);
  }
}

/** The conversation as it was read, and what happened since. */
export function conversation(detail: SessionDetail, since: Happened[]): Conversation {
  const begin: Conversation = { detail, writing: null };
  return since.filter((h) => h.id > detail.live).reduce((at, h) => after(at, h.event), begin);
}

/** After these the server's own record has more than the events said. */
export function worthReading(event: StreamEvent): boolean {
  return ["run.completed", "run.waiting", "run.failed", "message.reset", "session.changed"].includes(event.type);
}

/** Whether an answer is awaited. */
export function busy(state: SessionDetail["state"] | undefined): boolean {
  return state === "queued" || state === "working";
}
