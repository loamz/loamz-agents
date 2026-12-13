import { createParser, type EventSourceMessage } from "eventsource-parser";
import { AGENTS_API_BASE, type StreamEvent } from "./api";

/** Something that happened in a conversation, and its number. Numbers only go up. */
export interface Happened {
  id: number;
  event: StreamEvent;
}

export function parseStreamEvent(msg: EventSourceMessage): Happened | null {
  if (!msg.data || !msg.id) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(msg.data);
  } catch {
    return null;
  }
  const id = Number(msg.id);
  if (!parsed || typeof parsed !== "object" || !("type" in parsed) || !Number.isFinite(id)) return null;
  return { id, event: parsed as StreamEvent };
}

interface LiveOptions {
  ws: string;
  session: string;
  /** Only what happened after this number. */
  after: number;
  token: string;
  signal: AbortSignal;
  onEvent: (happened: Happened) => void;
  fetchFn?: typeof fetch;
}

/** Reads the stream of a conversation until the server ends it or the connection breaks. */
export async function readLive({ ws, session, after, token, signal, onEvent, fetchFn = fetch }: LiveOptions): Promise<void> {
  const path = `/api/v1/workspaces/${encodeURIComponent(ws)}/sessions/${encodeURIComponent(session)}/live?after=${after}`;
  const res = await fetchFn(`${AGENTS_API_BASE}${path}`, {
    headers: { Authorization: `Bearer ${token}`, Accept: "text/event-stream" },
    signal,
  });
  if (!res.ok || !res.body) throw new Error(`The conversation's stream could not be opened (${res.status})`);
  const parser = createParser({
    onEvent(msg) {
      const happened = parseStreamEvent(msg);
      if (happened) onEvent(happened);
    },
  });
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return;
      parser.feed(decoder.decode(value, { stream: true }));
    }
  } finally {
    reader.releaseLock();
  }
}
