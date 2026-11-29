"use client";

import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Bot, MessageSquarePlus, Send, Square } from "lucide-react";
import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Select,
  Textarea,
  cn,
  toast,
} from "@/src/design";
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
import { ConversationFiles } from "./ConversationFiles";
import { ToolStep, type ToolStepItem } from "./ToolStep";

interface LiveTurn {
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

export function ChatWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("thread");

  const { token, workspace, serverMe } = useAuth();
  const api = useAgentsApi();

  const [threads, setThreads] = useState<ThreadView[]>([]);
  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loadingList, setLoadingList] = useState(true);

  const [detail, setDetail] = useState<ThreadDetail | null>(null);
  const [loadingThread, setLoadingThread] = useState(false);

  const [draft, setDraft] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [liveTurn, setLiveTurn] = useState<LiveTurn | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  const [newOpen, setNewOpen] = useState(false);
  const [answered, setAnswered] = useState(0);
  const [runsPython, setRunsPython] = useState(false);
  const [newAgentId, setNewAgentId] = useState<string>("__plain__");
  const [creating, setCreating] = useState(false);

  const loadSidebar = useCallback(async () => {
    if (!api) return;
    setLoadingList(true);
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
    void loadSidebar();
  }, [loadSidebar]);

  const loadThread = useCallback(
    async (id: string) => {
      if (!api) return;
      setLoadingThread(true);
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
    if (!selectedId) {
      setDetail(null);
      return;
    }
    void loadThread(selectedId);
  }, [selectedId, loadThread]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [detail?.messages.length, liveTurn?.text, liveTurn?.tools.length]);

  const agentById = useMemo(() => new Map(agents.map((a) => [a.id, a])), [agents]);
  const publishedAgents = useMemo(() => agents.filter((a) => a.published_version > 0), [agents]);

  const createThread = async (agentId: string | null) => {
    if (!api) return null;
    setCreating(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/threads", {
        params: { path: { ws: workspace } },
        body: { agent_id: agentId },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create conversation"));
        return null;
      }
      setThreads((prev) => [res.data!, ...prev]);
      router.push(`/chat/?thread=${encodeURIComponent(res.data.id)}`);
      setNewOpen(false);
      return res.data;
    } finally {
      setCreating(false);
    }
  };

  const handleSend = async () => {
    const text = draft.trim();
    if (!text || !token || !api || streaming) return;

    let threadId = selectedId;
    if (!threadId) {
      const created = await createThread(newAgentId === "__plain__" ? null : newAgentId);
      if (!created) return;
      threadId = created.id;
    }

    setDraft("");
    setStreaming(true);
    const optimisticUser: MessageView = {
      id: `local-${Date.now()}`,
      role: "user",
      text,
      calls: [],
      failed: false,
      created_ms: Date.now(),
    };
    setDetail((prev) =>
      prev
        ? { ...prev, messages: [...prev.messages, optimisticUser] }
        : {
            id: threadId,
            title: text.slice(0, 60),
            agent_id: newAgentId === "__plain__" ? "" : newAgentId,
            created_ms: Date.now(),
            updated_ms: Date.now(),
            messages: [optimisticUser],
          },
    );
    setLiveTurn({ runId: null, text: "", tools: [], error: null });

    const ctrl = new AbortController();
    abortRef.current = ctrl;

    try {
      await streamThreadMessage({
        ws: workspace,
        threadId,
        text,
        token,
        signal: ctrl.signal,
        onEvent(ev) {
          setLiveTurn((cur) => {
            const base: LiveTurn = cur ?? { runId: null, text: "", tools: [], error: null };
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
      await loadThread(threadId);
      await loadSidebar();
      setLiveTurn(null);
      setAnswered((n) => n + 1);
    } catch (err) {
      if (!(err instanceof Error && err.name === "AbortError")) {
        const msg = formatProblem(err, "Stream interrupted");
        setLiveTurn((cur) => (cur ? { ...cur, error: msg } : null));
        toast.error(msg);
      }
    } finally {
      abortRef.current = null;
      setStreaming(false);
    }
  };

  const handleStop = async () => {
    if (!api || !selectedId) return;
    abortRef.current?.abort();
    await api.POST("/api/v1/workspaces/{ws}/threads/{id}/stop", {
      params: { path: { ws: workspace, id: selectedId } },
    });
    setStreaming(false);
    await loadThread(selectedId);
    setLiveTurn(null);
  };

  const displayMessages = useMemo(
    () => buildDisplayMessages(detail?.messages ?? []),
    [detail?.messages],
  );

  const activeAgent = detail?.agent_id ? agentById.get(detail.agent_id) : null;

  // Files are for the agent's Python, so they are offered where there is some.
  const talkingTo = detail ? detail.agent_id : newAgentId === "__plain__" ? "" : newAgentId;
  useEffect(() => {
    setRunsPython(false);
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

  return (
    <div className="flex h-full min-h-0 flex-1 overflow-hidden">
      {/* Threads column */}
      <section className="flex w-64 shrink-0 flex-col border-r border-border bg-surface">
        <div className="flex h-12 shrink-0 items-center justify-between border-b border-border px-3">
          <span className="text-sm font-medium text-foreground">Threads</span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setNewOpen(true)}
            aria-label="New conversation"
          >
            <MessageSquarePlus />
            <span>New</span>
          </Button>
        </div>
        <div className="flex-1 overflow-y-auto p-1.5">
          {loadingList && threads.length === 0 ? (
            <p className="px-2 py-4 text-xs text-muted">Loading threads…</p>
          ) : threads.length === 0 ? (
            <p className="px-2 py-4 text-xs text-muted">No conversations yet.</p>
          ) : (
            <ul className="space-y-0.5">
              {threads.map((t) => {
                const active = t.id === selectedId;
                return (
                  <li key={t.id} className="flex h-8 items-center rounded-md">
                    <button
                      type="button"
                      onClick={() => router.push(`/chat/?thread=${encodeURIComponent(t.id)}`)}
                      className={cn(
                        "flex h-8 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md px-2 text-left text-sm transition-colors",
                        active
                          ? "bg-card-hover font-medium text-foreground"
                          : "text-muted hover:bg-card-hover hover:text-foreground",
                      )}
                    >
                      <span className="truncate">{t.title || "New conversation"}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </section>

      {/* Main conversation pane */}
      <section className="flex min-w-0 flex-1 flex-col bg-background">
        {/* 48px header */}
        <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
          <div className="flex min-w-0 items-center gap-2">
            <h1 className="truncate text-sm font-semibold text-foreground">
              {detail ? detail.title || "New conversation" : "New conversation"}
            </h1>
            {detail ? (
              <Badge>
                {activeAgent ? activeAgent.name : detail.agent_id ? "Agent" : "Plain assistant"}
              </Badge>
            ) : (
              <Select
                value={newAgentId}
                onValueChange={setNewAgentId}
                options={[
                  { value: "__plain__", label: "Plain assistant" },
                  ...publishedAgents.map((a) => ({ value: a.id, label: a.name })),
                ]}
                aria-label="Assistant"
              />
            )}
          </div>
          {streaming && (
            <Button size="sm" variant="secondary" onClick={() => void handleStop()}>
              <Square />
              <span>Stop</span>
            </Button>
          )}
        </header>

        {/* Messages */}
        <div className="flex-1 overflow-y-auto px-4 py-6">
          <div className="mx-auto flex w-full max-w-[var(--chat-width)] flex-col gap-4">
            {!selectedId && !liveTurn && (
              <div className="rounded-xl border border-border bg-card p-6 text-center shadow-sm">
                <div className="mx-auto mb-3 flex size-10 items-center justify-center rounded-full bg-surface-alt text-accent">
                  <Bot />
                </div>
                <h2 className="text-sm font-semibold text-foreground">Start a conversation</h2>
                <p className="mt-1 text-xs text-muted">
                  Ask the plain assistant or pick a published agent from the selector above.
                </p>
              </div>
            )}

            {loadingThread && !detail && (
              <p className="text-center text-xs text-muted">Loading conversation…</p>
            )}

            {displayMessages.map((m) => (
              <div
                key={m.id}
                className={cn(
                  "flex flex-col",
                  m.role === "user" ? "items-end" : "items-start",
                )}
              >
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
              </div>
            ))}

            {liveTurn && (
              <div className="flex flex-col items-start">
                <div className="w-full py-1 text-sm leading-relaxed text-foreground">
                  {liveTurn.tools.map((step) => (
                    <ToolStep key={step.id} step={step} />
                  ))}
                  {liveTurn.text ? (
                    <Markdown text={liveTurn.text} />
                  ) : (
                    !liveTurn.error &&
                    liveTurn.tools.length === 0 && (
                      <span className="text-xs text-muted">Thinking…</span>
                    )
                  )}
                  {liveTurn.error && (
                    <p className="mt-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">
                      {liveTurn.error}
                    </p>
                  )}
                </div>
              </div>
            )}
            <div ref={bottomRef} />
          </div>
        </div>

        {/* Composer */}
        <div className="shrink-0 border-t border-border bg-background px-4 py-3">
          {runsPython && (
            <ConversationFiles
              threadId={selectedId}
              revision={answered}
              ensureThread={async () => selectedId ?? (await createThread(talkingTo || null))?.id ?? null}
            />
          )}
          <div className="mx-auto flex w-full max-w-[var(--chat-width)] items-end gap-2">
            <Textarea
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              placeholder="Message…"
              rows={2}
              className="min-h-10 flex-1 resize-none"
              disabled={streaming}
            />
            {streaming ? (
              <Button variant="secondary" onClick={() => void handleStop()} aria-label="Stop">
                <Square />
                <span>Stop</span>
              </Button>
            ) : (
              <Button onClick={() => void handleSend()} disabled={!draft.trim()} aria-label="Send">
                <Send />
                <span>Send</span>
              </Button>
            )}
          </div>
        </div>
      </section>

      <Dialog open={newOpen} onOpenChange={setNewOpen}>
        <DialogContent title="New conversation">
          <div className="space-y-3 py-2">
            <label className="block text-xs font-medium text-muted">Talk to</label>
            <Select
              value={newAgentId}
              onValueChange={setNewAgentId}
              options={[
                { value: "__plain__", label: "Plain assistant" },
                ...publishedAgents.map((a) => ({ value: a.id, label: a.name })),
              ]}
            />
          </div>
          <DialogFooter>
            <Button variant="ghost" onClick={() => setNewOpen(false)}>
              Cancel
            </Button>
            <Button
              disabled={creating}
              onClick={() => void createThread(newAgentId === "__plain__" ? null : newAgentId)}
            >
              Start chat
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
