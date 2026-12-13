import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ArrowUp, Square } from "lucide-react";
import { Badge, Select, confirmAction, toast } from "@/src/design";
import { formatProblem, type AgentView, type SessionView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { busy } from "./conversation";
import { AttachButton, FileChips, PickedChips, addPicked, useConversationFiles } from "./ConversationFiles";
import { HomeScreen } from "./HomeScreen";
import { Messages } from "./Messages";
import { ThreadSidebar } from "./ThreadSidebar";
import { TokenRing } from "./TokenRing";
import { useConversation } from "./useConversation";
import { VoiceRecorder } from "./VoiceRecorder";

export function ChatWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("thread");

  const { workspace, serverMe, me } = useAuth();
  const api = useAgentsApi();

  const [threads, setThreads] = useState<SessionView[]>([]);
  const [agents, setAgents] = useState<AgentView[]>([]);
  const [loadingList, setLoadingList] = useState(true);

  const talk = useConversation(selectedId);
  const shown = talk.detail;

  const [draft, setDraft] = useState("");
  const [picked, setPicked] = useState<File[]>([]);
  const [uploading, setUploading] = useState(false);
  const boxRef = useRef<HTMLTextAreaElement | null>(null);
  const [runsPython, setRunsPython] = useState(false);
  const [newAgentId, setNewAgentId] = useState<string>("__plain__");

  const loadSidebar = useCallback(async () => {
    if (!api) return;
    try {
      const [tRes, aRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/sessions", { params: { path: { ws: workspace } } }),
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

  // Also when an answer has ended, or the conversation got its title.
  useEffect(() => {
    void (async () => loadSidebar())();
  }, [loadSidebar, talk.ended, shown?.title]);

  const agentById = useMemo(() => new Map(agents.map((a) => [a.id, a])), [agents]);
  const publishedAgents = useMemo(() => agents.filter((a) => a.published_version > 0), [agents]);

  const createThread = async (agentId: string | null) => {
    if (!api) return null;
    const res = await api.POST("/api/v1/workspaces/{ws}/sessions", {
      params: { path: { ws: workspace } },
      body: { agent_id: agentId },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not create conversation"));
      return null;
    }
    setThreads((prev) => [res.data!, ...prev]);
    router.push(`/chat/?thread=${encodeURIComponent(res.data.id)}`);
    return res.data;
  };

  const handleSend = async () => {
    const text = draft.trim();
    const sending = picked;
    if ((!text && sending.length === 0) || !api || uploading) return;

    setDraft("");
    setPicked([]);
    setUploading(true);
    const sent = await (async () => {
      const id = selectedId ?? (await createThread(newAgentId === "__plain__" ? null : newAgentId))?.id;
      if (!id) return false;
      const files = sending.length > 0 ? await folder.upload(id, sending) : [];
      setUploading(false);
      return files !== null && talk.send(id, text, files);
    })();
    setUploading(false);
    if (sent) return;
    // Nothing was said after all: what was written and picked goes back into the box.
    setDraft((now) => now || text);
    setPicked((now) => (now.length > 0 ? now : sending));
  };

  const renameThread = async (id: string, title: string) => {
    if (!api) return;
    const res = await api.PATCH("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws: workspace, id } },
      body: { title },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not rename"));
      return;
    }
    setThreads((all) => all.map((t) => (t.id === id ? { ...t, title } : t)));
    talk.refresh();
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
    const res = await api.DELETE("/api/v1/workspaces/{ws}/sessions/{id}", { params: { path: { ws: workspace, id } } });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete"));
      return;
    }
    setThreads((all) => all.filter((t) => t.id !== id));
    if (selectedId === id) router.push("/chat/");
  };

  const activeAgent = shown?.agent_id ? agentById.get(shown.agent_id) : null;

  // Files are for the agent's Python, so they are offered where there is some.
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

  const folder = useConversationFiles({ threadId: serverMe?.standalone ? selectedId : null, revision: talk.ended });

  const answering = busy(shown?.state) || talk.sending.length > 0;
  const writes = Boolean(draft.trim()) || picked.length > 0;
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
            <Messages talk={talk} onOpenFile={(path) => void folder.download(path)} />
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
                <TokenRing revision={talk.ended} />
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
                  disabled={uploading}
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
                {answering && !writes ? (
                  <button
                    type="button"
                    onClick={() => void talk.stop()}
                    aria-label="Stop"
                    className="loamz-press flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-full bg-accent-2 text-accent-2-foreground"
                  >
                    <Square className="size-3.5" />
                  </button>
                ) : (
                  <button
                    type="submit"
                    disabled={!writes || uploading}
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
