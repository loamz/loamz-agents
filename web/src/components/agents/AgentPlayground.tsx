import { useCallback, useState } from "react";
import { MessageSquareText, Plus, X } from "lucide-react";
import { Badge, Button } from "@/src/design";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { formatProblem } from "@/src/lib/api";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";
import { LoadError } from "../LoadError";
import { Conversation } from "../chat/Conversation";
import { openTestChat, startTestChat } from "./testChat";

interface Props {
  agentId: string;
  name: string;
  version: number;
  close: () => void;
}

export function AgentPlayground({ agentId, name, version, close }: Props) {
  const api = useAgentsApi();
  const { workspace } = useAuth();
  const [session, setSession] = useState<string>();
  const [error, setError] = useState("");
  const [starting, setStarting] = useState(false);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      try {
        const id = await openTestChat(api, workspace, agentId, version, isCurrent);
        if (isCurrent()) {
          setSession(id);
          setError("");
        }
      } catch (reason) {
        if (isCurrent()) setError(formatProblem(reason, "Could not open the playground"));
      }
    },
    [api, workspace, agentId, version],
  );
  const { loading, reload } = useWorkspaceLoad(!!api, read);
  async function start() {
    if (!api) return;
    setStarting(true);
    try {
      setSession(await startTestChat(api, workspace, agentId, version));
      setError("");
    } catch (reason) {
      setError(formatProblem(reason, "Could not start a test chat"));
    } finally {
      setStarting(false);
    }
  }
  return (
    <aside
      aria-label="Playground"
      className="fixed inset-0 z-40 flex flex-col bg-background @4xl:static @4xl:z-auto @4xl:w-[42%] @4xl:shrink-0 @4xl:border-l @4xl:border-border"
    >
      <header className="flex h-14 shrink-0 items-center gap-2 border-b border-border px-3">
        <h2 className="text-sm font-semibold">Playground</h2>
        {session && !loading && !error && <Badge tone="accent">Testing v{version}</Badge>}
        <Button size="sm" className="ml-auto" disabled={loading || starting} onClick={start}>
          <Plus />
          New chat
        </Button>
        <Button size="icon-sm" variant="ghost" aria-label="Close playground" onClick={close}>
          <X />
        </Button>
      </header>
      {loading || starting ? (
        <p role="status" className="p-4 text-sm text-muted">
          Opening test chat…
        </p>
      ) : error ? (
        <LoadError message={error} retry={reload} />
      ) : (
        session && (
          <Conversation key={session} sessionId={session} welcome={<Welcome name={name} version={version} />} />
        )
      )}
    </aside>
  );
}

function Welcome({ name, version }: { name: string; version: number }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
      <div className="mb-1 rounded-xl bg-accent/10 p-3 text-accent">
        <MessageSquareText className="icon-free size-6" />
      </div>
      <h3 className="max-w-full break-words text-base font-semibold">Test {name}</h3>
      <p className="max-w-64 text-sm leading-relaxed text-muted">
        Send a message to try v{version}. This conversation stays in your playground.
      </p>
    </div>
  );
}
