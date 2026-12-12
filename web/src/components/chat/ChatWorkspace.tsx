import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ArrowUp, Square } from "lucide-react";
import { Badge, Select, cn, confirmAction, toast } from "@/src/design";
import {
  formatProblem,
  type AgentView,
  type MessageView,
  type ThreadDetail,
  type ThreadView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { streamThreadMessage } from "@/src/lib/sse";
import { Markdown } from "@/src/components/Markdown";
import { AttachButton, FileChips, PickedChips, SentFiles, addPicked, useConversationFiles } from "./ConversationFiles";
import { AudioPlayer } from "./AudioPlayer";
import { HomeScreen } from "./HomeScreen";
import { StreamedText } from "./StreamedText";
import { ThreadSidebar } from "./ThreadSidebar";
import { TokenRing } from "./TokenRing";
import { ToolStep, type ToolStepItem } from "./ToolStep";
import { VoiceRecorder } from "./VoiceRecorder";

interface LiveTurn {
  /** The conversation it is answering: the person may be looking at another. */
  threadId: string;
  runId: string | null;
  text: string;
  tools: ToolStepItem[];
  error: string | null;
}

/** Pair assistant tool calls with subsequent `role === "tool"` responses for clean rendering. */
function buildDisplayMessages(messages: MessageView[]) {
  const toolAnswers = new Map<string, MessageView>();
  for (const m of messages) {
    if (m.role === "tool" && m.call_id) {
      toolAnswers.set(m.call_id, m);
    }
  }
  return messages
    .filter((m) => m.role !== "tool")
    .map((m) => ({
      ...m,
      resolvedTools: (m.calls ?? []).map<ToolStepItem>((c) => ({
        id: c.id,
        name: c.name,
        arguments: c.arguments,
        status: toolAnswers.get(c.id)?.failed ? "error" : "done",
        output: toolAnswers.get(c.id)?.text,
      })),
    }));
}

/** What was just said, shown until the server's own record of it is read. */
function optimisticThread(id: string, agentId: string, text: string, files: string[]): ThreadDetail {
  const now = Date.now();
  return {
    id,
    title: (text || files[0] || "").slice(0, 60),
    agent_id: agentId,
    created_ms: now,
    updated_ms: now,
    messages: [{ id: `local-${now}`, role: "user", text, calls: [], files, failed: false, created_ms: now }],
  };
}

export function ChatWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("thread");

  const { token, workspace, serverMe, me } = useAuth();
  const api = useAgentsApi();

  const [threads, setThreads] = useState<ThreadView[]>([]);
  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loadingList, setLoadingList] = useState(true);

  const [detail, setDetail] = useState<ThreadDetail | null>(null);
  const [loadingThread, setLoadingThread] = useState(false);

  const [draft, setDraft] = useState("");
  const [picked, setPicked] = useState<File[]>([]);
  const [streaming, setStreaming] = useState(false);
  const [liveTurn, setLiveTurn] = useState<LiveTurn | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const boxRef = useRef<HTMLTextAreaElement | null>(null);
  /** The conversation being answered, and the one on screen: a finished answer must not replace what the person moved to. */
  const answeringRef = useRef<string | null>(null);
  const shownRef = useRef<string | null>(selectedId);
  const heldRef = useRef<string | null>(null);

  useEffect(() => {
    shownRef.current = selectedId;
  }, [selectedId]);

  const [answered, setAnswered] = useState(0);
  const [runsPython, setRunsPython] = useState(false);
  const [newAgentId, setNewAgentId] = useState<string>("__plain__");

  const loadSidebar = useCallback(async () => {
    if (!api) return;
    try {
      const [tRes, aRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/threads", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } }),
      ]);
      if (tRes.data) setThreads(tRes.data.items);
      if (aRes.data) setAgents(aRes.data.items);
    } catch (err) {
      toast.error(formatProblem(err, "Could not load conversations"));
    } finally {
      setLoadingList(false);
    }
  }, [api, workspace]);

  useEffect(() => {
    let cancelled = false;
    if (!api) return;
    void (async () => {
      try {
        const [tRes, aRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/threads", { params: { path: { ws: workspace } } }),
          api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } }),
        ]);
        if (cancelled) return;
        if (tRes.data) setThreads(tRes.data.items);
        if (aRes.data) setAgents(aRes.data.items);
      } catch (err) {
        if (!cancelled) toast.error(formatProblem(err, "Could not load conversations"));
      } finally {
        if (!cancelled) setLoadingList(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace]);

  const loadThread = useCallback(
    async (id: string) => {
      if (!api) return;
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/threads/{id}", {
          params: { path: { ws: workspace, id } },
        });
        if (res.error) {
          toast.error(formatProblem(res.error, "Could not open thread"));
          setDetail(null);
        } else if (res.data) {
          setDetail(res.data);
        }
      } finally {
        setLoadingThread(false);
      }
    },
    [api, workspace],
  );

  useEffect(() => {
    if (!selectedId || !api) return;
    // While it is being answered, what is on screen is newer than what the server has written down.
    if (answeringRef.current === selectedId && heldRef.current === selectedId) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/threads/{id}", {
          params: { path: { ws: workspace, id: selectedId } },
        });
        if (cancelled) return;
        if (res.error) {
          toast.error(formatProblem(res.error, "Could not open thread"));
          setDetail(null);
        } else if (res.data) {
          // A conversation made a moment ago is fetched while still empty: what was just sent stays.
          const loaded = res.data;
          const answering = answeringRef.current === loaded.id;
          setDetail((held) => (answering && held?.id === loaded.id ? held : loaded));
        }
      } finally {
        if (!cancelled) setLoadingThread(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedId, api, workspace]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [detail?.messages.length, liveTurn?.text, liveTurn?.tools.length]);

  const agentById = useMemo(() => new Map(agents.map((a) => [a.id, a])), [agents]);
  const publishedAgents = useMemo(() => agents.filter((a) => a.published_version > 0), [agents]);

  const createThread = async (agentId: string | null, answering = false) => {
    if (!api) return null;
    const res = await api.POST("/api/v1/workspaces/{ws}/threads", {
      params: { path: { ws: workspace } },
      body: { agent_id: agentId },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not create conversation"));
      return null;
    }
    if (answering) answeringRef.current = res.data.id;
    setThreads((prev) => [res.data!, ...prev]);
    router.push(`/chat/?thread=${encodeURIComponent(res.data.id)}`);
    return res.data;
  };

  const handleSend = async () => {
    const text = draft.trim();
    const sending = picked;
    if ((!text && sending.length === 0) || !token || !api || streaming) return;

    let threadId = selectedId;
    if (!threadId) {
      const created = await createThread(newAgentId === "__plain__" ? null : newAgentId, true);
      if (!created) return;
      threadId = created.id;
    }
    answeringRef.current = threadId;

    setDraft("");
    setPicked([]);
    setStreaming(true);
    /** Nothing was said after all: what was written and picked goes back into the box. */
    const giveBack = () => {
      setDraft((now) => now || text);
      setPicked((now) => (now.length > 0 ? now : sending));
    };
    const files = sending.length > 0 ? await folder.upload(threadId, sending) : [];
    if (!files) {
      giveBack();
      answeringRef.current = null;
      setStreaming(false);
      return;
    }
    const optimistic = optimisticThread(threadId, newAgentId === "__plain__" ? "" : newAgentId, text, files);
    setDetail((prev) =>
      prev?.id === threadId ? { ...prev, messages: [...prev.messages, ...optimistic.messages] } : optimistic,
    );
    setLiveTurn({ threadId, runId: null, text: "", tools: [], error: null });

    const ctrl = new AbortController();
    abortRef.current = ctrl;
    let started = false;

    try {
      await streamThreadMessage({
        ws: workspace,
        threadId,
        text,
        files,
        token,
        signal: ctrl.signal,
        onEvent(ev) {
          started = true;
          setLiveTurn((cur) => {
            const base: LiveTurn = cur ?? { threadId, runId: null, text: "", tools: [], error: null };
            switch (ev.type) {
              case "run.started":
                return { ...base, runId: ev.run_id };
              case "message.delta":
                return { ...base, text: base.text + ev.text };
              case "tool.started":
                return {
                  ...base,
                  tools: [
                    ...base.tools,
                    { id: ev.id, name: ev.name, arguments: ev.arguments, status: "running" },
                  ],
                };
              case "tool.finished":
                return {
                  ...base,
                  tools: base.tools.map((t) =>
                    t.id === ev.id
                      ? { ...t, status: ev.ok ? "done" : "error", output: ev.output }
                      : t,
                  ),
                };
              case "run.completed":
                return { ...base, text: ev.text || base.text };
              case "run.failed":
                return { ...base, error: ev.reason };
            }
          });
        },
      });
      answeringRef.current = null;
      if (shownRef.current === threadId) await loadThread(threadId);
      await loadSidebar();
      setLiveTurn(null);
      setAnswered((n) => n + 1);
    } catch (err) {
      if (!(err instanceof Error && err.name === "AbortError")) {
        const msg = formatProblem(err, "Stream interrupted");
        setLiveTurn((cur) => (cur ? { ...cur, error: msg } : null));
        toast.error(msg);
        if (!started) giveBack();
      }
    } finally {
      answeringRef.current = null;
      abortRef.current = null;
      setStreaming(false);
    }
  };

  const renameThread = async (id: string, title: string) => {
    if (!api) return;
    const res = await api.PATCH("/api/v1/workspaces/{ws}/threads/{id}", {
      params: { path: { ws: workspace, id } },
      body: { title },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not rename"));
      return;
    }
    setThreads((all) => all.map((t) => (t.id === id ? { ...t, title } : t)));
    setDetail((d) => (d && d.id === id ? { ...d, title } : d));
  };

  const deleteThread = async (id: string) => {
    if (!api) return;
    const ok = await confirmAction({
      title: "Delete this conversation?",
      description: "What was said, and the files it made, are removed. The tokens it used stay counted.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/threads/{id}", { params: { path: { ws: workspace, id } } });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete"));
      return;
    }
    setThreads((all) => all.filter((t) => t.id !== id));
    if (shownRef.current === id) {
      setDetail(null);
      router.push("/chat/");
    }
  };

  const handleStop = async () => {
    const answering = liveTurn?.threadId;
    if (!api || !answering) return;
    abortRef.current?.abort();
    await api.POST("/api/v1/workspaces/{ws}/threads/{id}/stop", {
      params: { path: { ws: workspace, id: answering } },
    });
    setStreaming(false);
    if (shownRef.current === answering) await loadThread(answering);
    setLiveTurn(null);
  };

  const displayMessages = useMemo(
    () => buildDisplayMessages(detail?.messages ?? []),
    [detail?.messages],
  );

  const activeAgent = detail?.agent_id ? agentById.get(detail.agent_id) : null;

  // Files are for the agent's Python, so they are offered where there is some.
  const shown = selectedId && detail && detail.id === selectedId ? detail : null;
  const talkingTo = shown ? shown.agent_id : newAgentId === "__plain__" ? "" : newAgentId;
  useEffect(() => {
    if (!api || !talkingTo || !serverMe?.standalone) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/agents/{id}", { params: { path: { ws: workspace, id: talkingTo } } });
      const current = res.data?.versions.find((v) => v.version === res.data.published_version) ?? res.data?.versions[0];
      if (!cancelled) setRunsPython(Boolean(current?.tools.includes("run_python")));
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, talkingTo, serverMe?.standalone]);

  const effectiveRunsPython = Boolean(api && talkingTo && serverMe?.standalone && runsPython);

  const folder = useConversationFiles({ threadId: serverMe?.standalone ? selectedId : null, revision: answered });

  const live = liveTurn && liveTurn.threadId === selectedId ? liveTurn : null;
  useEffect(() => {
    heldRef.current = shown?.id ?? null;
  }, [shown?.id]);
  const empty = !selectedId;

  // The box grows with its text, up to a point.
  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${Math.min(box.scrollHeight, 192)}px`;
  }, [draft]);

  return (
    <div className="flex h-full min-h-0 flex-1 overflow-hidden">
      <ThreadSidebar
        threads={threads}
        loading={loadingList}
        selected={selectedId}
        onSelect={(id) => router.push(`/chat/?thread=${encodeURIComponent(id)}`)}
        onRename={(id, title) => void renameThread(id, title)}
        onDelete={(id) => void deleteThread(id)}
        onNew={() => {
          setDetail(null);
          router.push("/chat/");
          boxRef.current?.focus();
        }}
      />

      <section className="console-body flex min-w-0 flex-1 flex-col bg-background">
        {shown && (
          <header className="flex h-12 shrink-0 items-center gap-2 px-4">
            <h1 className="truncate text-sm font-semibold text-foreground">{shown.title || "New conversation"}</h1>
            <Badge>{activeAgent ? activeAgent.name : shown.agent_id ? "Agent" : "Plain assistant"}</Badge>
          </header>
        )}

        <div className="min-h-0 flex-1">
          {empty ? (
            <HomeScreen
              name={me?.name || serverMe?.name}
              onMakeAgent={() => router.push("/agents/new/")}
              onAddKnowledge={() => router.push("/knowledge/")}
            />
          ) : (
            <div className="h-full overflow-y-auto px-4 py-6">
              <div className="mx-auto flex w-full max-w-chat flex-col gap-4">
                {loadingThread && !shown && <p className="text-center text-xs text-muted">Loading conversation…</p>}

            {(shown ? displayMessages : []).map((m) => (
              <div
                key={m.id}
                className={cn(
                  "flex flex-col",
                  m.role === "user" ? "items-end" : "items-start",
                )}
              >
                <SentFiles paths={m.files} onOpen={(path) => void folder.download(path)} />
                {(m.role !== "user" || m.text) && (
                <div
                  className={cn(
                    "max-w-[85%] rounded-xl px-4 py-2.5 text-sm leading-relaxed",
                    m.role === "user"
                      ? "bg-bubble text-foreground"
                      : "w-full max-w-none bg-transparent px-0 py-1 text-foreground",
                  )}
                >
                  {m.resolvedTools.length > 0 && (
                    <div className="mb-2">
                      {m.resolvedTools.map((step) => (
                        <ToolStep key={step.id} step={step} />
                      ))}
                    </div>
                  )}
                  {m.text &&
                    (m.role === "user" ? (
                      <div className="whitespace-pre-wrap">{m.text}</div>
                    ) : (
                      <Markdown text={m.text} />
                    ))}
                </div>
                )}
                {m.role !== "user" && m.text.trim().length > 0 && (
                  <div className="mt-0.5 flex items-center gap-1">
                    <AudioPlayer text={m.text} />
                  </div>
                )}
              </div>
            ))}

            {live && (
              <div className="flex flex-col items-start">
                <div className="w-full py-1 text-sm leading-relaxed text-foreground">
                  {live.tools.map((step) => (
                    <ToolStep key={step.id} step={step} />
                  ))}
                  {live.text ? (
                    <StreamedText text={live.text} />
                  ) : (
                    !live.error &&
                    live.tools.length === 0 && (
                      <span className="text-xs text-muted">Thinking…</span>
                    )
                  )}
                  {live.error && (
                    <p className="mt-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
                      {live.error}
                    </p>
                  )}
                </div>
              </div>
            )}
                <div ref={bottomRef} />
              </div>
            </div>
          )}
        </div>

        {/* Message box: the text on top; attach, the allowance, who answers and send underneath. */}
        <div className="shrink-0 px-3 pb-3 sm:px-4 sm:pb-4">
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleSend();
            }}
            className="mx-auto flex w-full max-w-chat flex-col rounded-xl bg-card px-3 py-2 shadow-md"
          >
            {effectiveRunsPython && <FileChips folder={folder} />}
            <PickedChips files={picked} onRemove={(i) => setPicked((all) => all.filter((_, n) => n !== i))} />
            <textarea
              ref={boxRef}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onPaste={(e) => {
                const pasted = Array.from(e.clipboardData.files);
                if (pasted.length === 0 || !serverMe?.standalone) return;
                e.preventDefault();
                setPicked((all) => addPicked(all, pasted));
              }}
              onKeyDown={(e) => {
                // Enter sends, Shift+Enter is a new line; not while an input method is composing.
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              rows={1}
              placeholder="Ask anything"
              aria-label="Message"
              className="max-h-48 w-full resize-none overflow-y-auto bg-transparent px-2 py-2.5 text-[15px] text-foreground outline-none placeholder:text-muted"
            />
            <div className="flex items-center gap-1.5 px-1 pb-0.5 pt-0.5">
              {serverMe?.standalone && <AttachButton onFiles={(more) => setPicked((all) => addPicked(all, more))} />}
              <div className="ml-auto flex min-w-0 items-center gap-1.5">
                <TokenRing revision={answered} />
                {!selectedId && (
                  <Select
                    size="sm"
                    value={newAgentId}
                    onValueChange={setNewAgentId}
                    options={[
                      { value: "__plain__", label: "Plain assistant" },
                      ...publishedAgents.map((a) => ({ value: a.id, label: a.name })),
                    ]}
                    aria-label="Assistant"
                  />
                )}
                <VoiceRecorder
                  disabled={streaming}
                  onTranscript={(text) => {
                    setDraft((prev) => {
                      const trimmed = text.trim();
                      if (!trimmed) return prev;
                      if (!prev.trim()) return trimmed;
                      return `${prev.trimEnd()} ${trimmed}`;
                    });
                    boxRef.current?.focus();
                  }}
                />
                {streaming && live ? (
                  <button
                    type="button"
                    onClick={() => void handleStop()}
                    aria-label="Stop"
                    className="loamz-press flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-full bg-accent-2 text-accent-2-foreground"
                  >
                    <Square className="size-3.5" />
                  </button>
                ) : (
                  <button
                    type="submit"
                    disabled={(!draft.trim() && picked.length === 0) || streaming}
                    aria-label="Send"
                    className="loamz-press flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-full bg-accent-2 text-accent-2-foreground disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    <ArrowUp className="size-5" />
                  </button>
                )}
              </div>
            </div>
          </form>
        </div>
      </section>
    </div>
  );
}
