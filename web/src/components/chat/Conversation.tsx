import { LoadError } from "../LoadError";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { Badge } from "@/src/design";
import { Composer } from "./Composer";
import { FileChips, useConversationFiles } from "./ConversationFiles";
import { Messages } from "./Messages";
import { TokenRing } from "./TokenRing";
import { busy } from "./conversation";
import { useAgentInfo } from "./useAgentInfo";
import { useConversation } from "./useConversation";

/** What a conversation needs that is only made when its first message is sent. */
export interface NewConversation {
  /** Who will answer; empty for the plain assistant. */
  agentId: string;
  /** Makes the session and gives its id, or `null` when it could not be made. */
  start: () => Promise<string | null>;
  /** Shown instead of messages. */
  welcome: ReactNode;
  /** Beside the buttons of the message box: choosing who answers. */
  agentPicker: ReactNode;
}

interface ConversationProps {
  sessionId: string | null;
  /** Needed while there is no session. */
  newConversation?: NewConversation;
  /** The name the page knows it by; without one, the conversation's own. */
  title?: string;
  /** A host with its own header can supply a welcome for an empty session. */
  welcome?: ReactNode;
  /** An answer ended, or the conversation got its title. */
  onChanged?: () => void;
  /** For a page that puts the cursor in the message box. */
  boxRef?: RefObject<HTMLTextAreaElement | null>;
}

/** One conversation: what was said, what is being said, and the box to say more. Where it stands and how large it is, the page decides. */
export function Conversation({
  sessionId,
  newConversation,
  title,
  welcome,
  onChanged,
  boxRef,
}: ConversationProps) {
  const talk = useConversation(sessionId);
  const folder = useConversationFiles({ threadId: sessionId, revision: talk.ended });
  const [uploading, setUploading] = useState(false);
  const ownBoxRef = useRef<HTMLTextAreaElement | null>(null);

  const session = talk.detail;
  const agentId = session ? session.agent_id : (newConversation?.agentId ?? "");
  const { agent, error: agentError, reload: retryAgent } = useAgentInfo(agentId);
  const ownTitle = session?.title;

  useEffect(() => {
    if (talk.ended > 0 || ownTitle) onChanged?.();
  }, [talk.ended, ownTitle, onChanged]);

  const uploadAll = async (id: string, files: File[]) => (files.length > 0 ? folder.upload(id, files) : []);

  const send = async (text: string, files: File[]): Promise<boolean> => {
    setUploading(true);
    const id = sessionId ?? (await newConversation?.start()) ?? null;
    const names = id ? await uploadAll(id, files) : null;
    setUploading(false);
    return id !== null && names !== null && talk.send(id, text, names);
  };

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {session && !welcome && (
        <header className="flex h-12 shrink-0 items-center gap-2 px-4">
          <h1 className="truncate text-sm font-semibold text-foreground">
            {title || ownTitle || "New conversation"}
          </h1>
          <Badge>{session.agent_id ? (agent?.name ?? "Agent") : "Plain assistant"}</Badge>
        </header>
      )}

      {talk.loadError && <LoadError message={talk.loadError} retry={talk.retry} />}
      {agentError && <LoadError message={agentError} retry={retryAgent} />}
      <div className="min-h-0 flex-1">
        {welcome &&
        session &&
        !session.messages.length &&
        !session.asks.length &&
        !session.failure &&
        !busy(session.state) &&
        !talk.writing &&
        !talk.sending.length ? (
          welcome
        ) : sessionId ? (
          <Messages talk={talk} onOpenFile={(path) => void folder.download(path)} />
        ) : (
          newConversation?.welcome
        )}
      </div>

      <div className="shrink-0 px-3 pb-3 sm:px-4 sm:pb-4">
        <Composer
          boxRef={boxRef ?? ownBoxRef}
          uploading={uploading}
          answering={busy(session?.state) || talk.sending.length > 0}
          onSend={send}
          onStop={() => void talk.stop()}
          above={agent?.runsPython && <FileChips folder={folder} />}
        >
          <TokenRing revision={talk.ended} />
          {!sessionId && newConversation?.agentPicker}
        </Composer>
      </div>
    </div>
  );
}
