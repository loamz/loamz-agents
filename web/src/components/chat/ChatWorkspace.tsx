import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useMemo, useRef, useState } from "react";
import { Select, confirmAction, toast } from "@/src/design";
import { formatProblem, type AgentView, type SessionView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { Conversation } from "./Conversation";
import { HomeScreen } from "./HomeScreen";
import { ThreadSidebar } from "./ThreadSidebar";

/** The choice of no agent; a select cannot have an empty value. */
const PLAIN_ASSISTANT = "__plain__";

const addressOf = (sessionId: string) => `/chat/?thread=${encodeURIComponent(sessionId)}`;

/** The chat page: the person's conversations on the left, and the one the address names. */
export function ChatWorkspace() {
  const router = useRouter();
  const selectedId = useSearchParams().get("thread");
  const { workspace, serverMe, me } = useAuth();
  const api = useAgentsApi();

  const [threads, setThreads] = useState<SessionView[]>([]);
  const [agents, setAgents] = useState<AgentView[]>([]);

  const [chosenAgent, setChosenAgent] = useState(PLAIN_ASSISTANT);
  const boxRef = useRef<HTMLTextAreaElement | null>(null);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [sessionList, agentList] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/sessions", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/agents", { params: { path: { ws: workspace } } }),
      ]);

      if (!isCurrent()) return;
      const chats = requireData(sessionList, "Could not load conversations");
      const available = requireData(agentList, "Could not load agents");
      setThreads(chats.items);
      setAgents(available.items);
    },
    [api, workspace],
  );
  const { loading: loadingList, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const agentChoices = useMemo(
    () => [
      { value: PLAIN_ASSISTANT, label: "Plain assistant" },
      ...agents.filter((a) => a.published_version > 0).map((a) => ({ value: a.id, label: a.name })),
    ],
    [agents],
  );
  const agentId = chosenAgent === PLAIN_ASSISTANT ? "" : chosenAgent;

  const start = async (): Promise<string | null> => {
    if (!api) return null;
    const { data, error } = await api.POST("/api/v1/workspaces/{ws}/sessions", {
      params: { path: { ws: workspace } },
      body: { agent_id: agentId || null },
    });
    if (!data) {
      toast.error(formatProblem(error, "Could not create conversation"));
      return null;
    }
    setThreads((all) => [data, ...all]);
    router.push(addressOf(data.id));
    return data.id;
  };

  const rename = async (id: string, title: string) => {
    if (!api) return;
    const { error } = await api.PATCH("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws: workspace, id } },
      body: { title },
    });
    if (error) {
      toast.error(formatProblem(error, "Could not rename"));
      return;
    }
    setThreads((all) => all.map((t) => (t.id === id ? { ...t, title } : t)));
  };

  const remove = async (id: string) => {
    if (!api) return;
    const confirmed = await confirmAction({
      title: "Delete this conversation?",
      description: "What was said, and the files it made, are removed. The tokens it used stay counted.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!confirmed) return;

    const { error } = await api.DELETE("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws: workspace, id } },
    });
    if (error) {
      toast.error(formatProblem(error, "Could not delete"));
      return;
    }
    setThreads((all) => all.filter((t) => t.id !== id));
    if (selectedId === id) router.push("/chat/");
  };

  return (
    <div className="flex h-full min-h-0 flex-1 overflow-hidden">
      <ThreadSidebar
        failure={loadError ? <LoadError message={loadError} retry={load} /> : null}
        threads={threads}
        loading={loadingList}
        selected={selectedId}
        onSelect={(id) => router.push(addressOf(id))}
        onRename={(id, title) => void rename(id, title)}
        onDelete={(id) => void remove(id)}
        onNew={() => {
          router.push("/chat/");
          boxRef.current?.focus();
        }}
      />

      <section className="console-body flex min-w-0 flex-1 flex-col bg-background">
        <Conversation
          sessionId={selectedId}
          title={threads.find((t) => t.id === selectedId)?.title}
          onChanged={load}
          boxRef={boxRef}
          newConversation={{
            agentId,
            start,
            welcome: (
              <HomeScreen
                name={me?.name || serverMe?.name}
                onMakeAgent={() => router.push("/agents/new/")}
                onAddKnowledge={() => router.push("/knowledge/")}
              />
            ),
            agentPicker: (
              <Select
                size="sm"
                value={chosenAgent}
                onValueChange={setChosenAgent}
                options={agentChoices}
                aria-label="Assistant"
              />
            ),
          }}
        />
      </section>
    </div>
  );
}
