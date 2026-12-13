import { useCallback, useEffect, useRef, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem, type SessionDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { GoneError, follow } from "@/src/lib/follow";
import { readLive, type Happened } from "@/src/lib/sse";
import { busy, conversation, worthReading, type Conversation } from "./conversation";

/** A message on its way to the server. */
interface Sending {
  id: string;
  session: string;
  text: string;
  files: string[];
  /** The messages there were when it was sent: one that is not among them and says the same is this one, arrived. */
  known: ReadonlySet<string>;
}

/** One conversation as it stands and as it goes on, for as long as it is on screen. */
export function useConversation(session: string | null) {
  const { token, workspace } = useAuth();
  const api = useAgentsApi();
  const [at, setAt] = useState<Conversation | null>(null);
  const [sending, setSending] = useState<Sending[]>([]);
  const [attempt, setAttempt] = useState(0);
  const [failure, setFailure] = useState<{ session: string; message: string } | null>(null);
  const [ended, setEnded] = useState(0);

  // The token is renewed while a conversation is open; the next stream takes the one there is then.
  const tokenRef = useRef(token);
  useEffect(() => {
    tokenRef.current = token;
  }, [token]);

  const base = useRef<{ detail: SessionDetail; since: Happened[] } | null>(null);
  /** The conversation on screen: a late answer about another one is not shown. */
  const showing = useRef<string | null>(null);
  const reads = useRef({ asked: 0, shown: 0 });

  const show = useCallback(() => {
    const now = base.current;
    setAt(now && conversation(now.detail, now.since));
  }, []);

  /** Reads the conversation again. `fresh` forgets what the stream said: it will be said again. */
  const read = useCallback(
    async (id: string, fresh: boolean) => {
      if (!api) return 0;
      const turn = (reads.current.asked += 1);
      const { data, error, response } = await api.GET("/api/v1/workspaces/{ws}/sessions/{id}", {
        params: { path: { ws: workspace, id } },
      });
      if (!data) {
        const why = formatProblem(error, "Could not open the conversation");
        throw response.status === 404 ? new GoneError(why) : new Error(why);
      }
      if (showing.current === data.id && turn > reads.current.shown) {
        reads.current.shown = turn;
        const since = fresh || !base.current ? [] : base.current.since.filter((h) => h.id > data.live);
        base.current = { detail: data, since };
        show();
      }
      return data.live;
    },
    [api, workspace, show],
  );

  const again = useCallback((id: string) => void read(id, false).catch(() => {}), [read]);

  useEffect(() => {
    if (!session || !api) return;
    const leave = new AbortController();
    showing.current = session;
    const live = (after: number, signal: AbortSignal, heard: () => void) =>
      readLive({
        ws: workspace,
        session,
        after,
        token: tokenRef.current ?? "",
        signal,
        onEvent(happened) {
          if (signal.aborted) return;
          heard();
          base.current?.since.push(happened);
          show();
          if (!worthReading(happened.event)) return;
          again(session);
          if (happened.event.type.startsWith("run.")) setEnded((n) => n + 1);
        },
      });
    const waits = () => {
      const now = base.current;
      return now !== null && busy(conversation(now.detail, now.since).detail.state);
    };
    // Keep reconnecting automatically while also letting the reader retry immediately.
    const readSession = async () => {
      try {
        const cursor = await read(session, true);
        if (!leave.signal.aborted) setFailure(null);
        return cursor;
      } catch (error) {
        if (!leave.signal.aborted)
          setFailure({ session, message: formatProblem(error, "Could not open the conversation") });
        throw error;
      }
    };
    void follow({ signal: leave.signal, read: readSession, live, busy: waits }).catch((error) => {
      if (!leave.signal.aborted)
        setFailure({ session, message: formatProblem(error, "Could not open the conversation") });
    });
    return () => {
      leave.abort();
      showing.current = null;
      base.current = null;
    };
  }, [session, api, workspace, read, again, show, attempt]);

  /** Says something; `false` when the server did not take it. */
  const send = async (id: string, text: string, files: string[]): Promise<boolean> => {
    if (!api) return false;
    const known = new Set(base.current?.detail.id === id ? base.current.detail.messages.map((m) => m.id) : []);
    const message: Sending = { id: crypto.randomUUID(), session: id, text, files, known };
    setSending((all) => [...all, message]);
    try {
      const { error, response } = await api.POST("/api/v1/workspaces/{ws}/sessions/{id}/messages", {
        params: { path: { ws: workspace, id } },
        body: { id: message.id, text, files },
      });
      if (error) {
        const why = formatProblem(error, "Could not send");
        // The server says which limit (5 hours, 7 days or 30 days) is used up.
        toast.error(
          response.status === 429 ? `${why}. A workspace admin can raise or clear the limit in Settings.` : why,
        );
        return false;
      }
      await read(id, false).catch(() => {});
      return true;
    } catch (error) {
      toast.error(formatProblem(error, "Could not send"));
      return false;
    } finally {
      setSending((all) => all.filter((m) => m.id !== message.id));
    }
  };

  const stop = async () => {
    if (!api || !session) return;
    // When it has just ended there is nothing to stop, and nothing to tell.
    await api.POST("/api/v1/workspaces/{ws}/sessions/{id}/stop", {
      params: { path: { ws: workspace, id: session } },
    });
    again(session);
  };

  const decide = async (ask: string, approve: boolean) => {
    if (!api || !session) return;
    const { error } = await api.POST("/api/v1/workspaces/{ws}/approvals/{id}", {
      params: { path: { ws: workspace, id: ask } },
      body: { approve },
    });
    if (error) toast.error(formatProblem(error, "Could not record the decision"));
    again(session);
  };

  const shown = at && at.detail.id === session ? at : null;
  const arrived = (m: Sending) =>
    shown?.detail.messages.some(
      (has) =>
        has.role === "user" &&
        !m.known.has(has.id) &&
        has.text === m.text &&
        has.files.join() === m.files.join(),
    );
  return {
    loadError: failure?.session === session ? failure.message : "",
    retry: () => {
      setFailure(null);
      setAttempt((value) => value + 1);
    },
    detail: shown?.detail ?? null,
    writing: shown?.writing ?? null,
    sending: sending.filter((m) => m.session === session && !arrived(m)),
    /** Goes up each time an answer ends. */
    ended,
    send,
    stop,
    decide,
  };
}
