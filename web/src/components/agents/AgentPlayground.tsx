import { useCallback, useState } from "react";
import { Plus, X } from "lucide-react";
import { Badge, Button } from "@/src/design";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { formatProblem } from "@/src/lib/api";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";
import { LoadError } from "../LoadError";
import { Conversation } from "../chat/Conversation";
import { openTestChat, startTestChat } from "./testChat";

interface Props {
  agentId: string;
  version: number;
  close: () => void;
}

export function AgentPlayground({ agentId, version, close }: Props) {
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
        <Badge>Testing v{version}</Badge>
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
        session && <Conversation key={session} sessionId={session} title="Test chat" />
      )}
    </aside>
  );
}
