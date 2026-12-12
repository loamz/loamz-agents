import { createParser, type EventSourceMessage } from "eventsource-parser";
import { AGENTS_API_BASE, type StreamEvent } from "./api";

interface StreamOptions {
  ws: string;
  threadId: string;
  text: string;
  /** Files already in the conversation's folder to send with it. */
  files?: string[];
  token: string;
  baseUrl?: string;
  signal?: AbortSignal;
  fetchFn?: typeof fetch;
  maxRetries?: number;
  retryDelayMs?: number;
  onEvent: (event: StreamEvent, eventId: number | null) => void;
}

export function parseStreamEvent(msg: EventSourceMessage): { event: StreamEvent; id: number | null } | null {
  if (!msg.data) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(msg.data);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || !("type" in parsed)) return null;
  const idNum = msg.id !== undefined && msg.id !== "" ? Number(msg.id) : NaN;
  return {
    event: parsed as StreamEvent,
    id: Number.isFinite(idNum) ? idNum : null,
  };
}

async function consumeSseResponse(
  res: Response,
  onParsed: (event: StreamEvent, id: number | null) => void,
): Promise<void> {
  if (!res.body) throw new Error("Empty response stream");
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  const parser = createParser({
    onEvent(msg) {
      const item = parseStreamEvent(msg);
      if (item) onParsed(item.event, item.id);
    },
  });

  try {
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (value) {
        parser.feed(decoder.decode(value, { stream: true }));
      }
    }
    parser.feed(decoder.decode());
  } finally {
    reader.releaseLock();
  }
}

/**
 * Sends a message to a thread and streams back `StreamEvent`s.
 * If the connection drops after `run.started` and before `run.completed` / `run.failed`,
 * automatically resumes via `GET .../runs/{run}/events?after=<lastId>`.
 */
export async function streamThreadMessage(opts: StreamOptions): Promise<void> {
  const base = (opts.baseUrl ?? AGENTS_API_BASE).replace(/\/$/, "");
  const fetchImpl = opts.fetchFn ?? fetch;
  const maxRetries = opts.maxRetries ?? 3;
  const retryDelayMs = opts.retryDelayMs ?? 400;

  let runId: string | null = null;
  let lastId: number | null = null;
  let terminal = false;

  const handleEvent = (ev: StreamEvent, id: number | null) => {
    if (id !== null && (lastId === null || id > lastId)) {
      lastId = id;
    }
    if (ev.type === "run.started") {
      runId = ev.run_id;
    } else if (ev.type === "run.completed" || ev.type === "run.failed") {
      terminal = true;
    }
    opts.onEvent(ev, id);
  };

  const postUrl = `${base}/api/v1/workspaces/${encodeURIComponent(opts.ws)}/threads/${encodeURIComponent(opts.threadId)}/messages`;
  let attempt = 0;

  while (!terminal) {
    if (opts.signal?.aborted) {
      throw new DOMException("Aborted", "AbortError");
    }

    try {
      const res =
        runId === null
          ? await fetchImpl(postUrl, {
              method: "POST",
              headers: {
                Authorization: `Bearer ${opts.token}`,
                "Content-Type": "application/json",
                Accept: "text/event-stream",
              },
              body: JSON.stringify({ text: opts.text, files: opts.files ?? [] }),
              signal: opts.signal,
            })
          : await fetchImpl(
              `${base}/api/v1/workspaces/${encodeURIComponent(opts.ws)}/threads/${encodeURIComponent(opts.threadId)}/runs/${encodeURIComponent(runId)}/events${lastId !== null ? `?after=${lastId}` : ""}`,
              {
                method: "GET",
                headers: {
                  Authorization: `Bearer ${opts.token}`,
                  Accept: "text/event-stream",
                  ...(lastId !== null ? { "Last-Event-ID": String(lastId) } : {}),
                },
                signal: opts.signal,
              },
            );

      if (!res.ok) {
        let msg = `Stream failed (${res.status})`;
        try {
          const problem = (await res.json()) as { detail?: string; title?: string };
          msg = problem.detail ?? problem.title ?? msg;
        } catch {
          /* ignore */
        }
        // The server says which limit (5 hours, 7 days or 30 days) is used up.
        if (res.status === 429) msg = `${msg}. A workspace admin can raise or clear the limit in Settings.`;
        throw new Error(msg);
      }

      await consumeSseResponse(res, handleEvent);

      if (terminal) return;
      if (runId === null) {
        throw new Error("Stream ended before run.started");
      }
    } catch (err) {
      if (opts.signal?.aborted || (err instanceof Error && err.name === "AbortError")) {
        throw err;
      }
      if (runId === null || attempt >= maxRetries) {
        throw err;
      }
    }

    attempt += 1;
    if (attempt > maxRetries) {
      throw new Error("Stream disconnected before completion");
    }
    if (retryDelayMs > 0) {
      await new Promise((r) => setTimeout(r, retryDelayMs));
    }
  }
}
