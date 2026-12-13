import { useEffect, useMemo, useRef, useState } from "react";
import { Check, X } from "lucide-react";
import { Button, cn } from "@/src/design";
import type { AskView, MessageView } from "@/src/lib/api";
import { Markdown } from "@/src/components/Markdown";
import { AudioPlayer } from "./AudioPlayer";
import { SentFiles } from "./ConversationFiles";
import { busy, type Writing } from "./conversation";
import { StreamedText } from "./StreamedText";
import { ToolStep, type ToolStepItem } from "./ToolStep";
import type { useConversation } from "./useConversation";

type Shown = Pick<MessageView, "id" | "role" | "text" | "files"> & { tools: ToolStepItem[] };

/** Each call of the assistant with the answer the tool gave. */
function withAnswers(messages: MessageView[]): Shown[] {
  const answers = new Map(messages.filter((m) => m.role === "tool").map((m) => [m.call_id, m]));
  return messages
    .filter((m) => m.role !== "tool")
    .map((m) => ({
      ...m,
      tools: m.calls.map((c) => ({
        id: c.id,
        name: c.name,
        arguments: c.arguments,
        status: answers.get(c.id)?.failed ? "error" : "done",
        output: answers.get(c.id)?.text,
      })),
    }));
}

function Message({ message: m, waits, onOpenFile }: { message: Shown; waits?: boolean; onOpenFile: (path: string) => void }) {
  return (
    <div className={cn("flex flex-col", m.role === "user" ? "items-end" : "items-start", waits && "opacity-60")}>
      <SentFiles paths={m.files} onOpen={onOpenFile} />
      {(m.role !== "user" || m.text) && (
        <div
          className={cn(
            "max-w-[85%] rounded-xl px-4 py-2.5 text-sm leading-relaxed",
            m.role === "user" ? "bg-bubble text-foreground" : "w-full max-w-none bg-transparent px-0 py-1 text-foreground",
          )}
        >
          {m.tools.length > 0 && (
            <div className="mb-2">
              {m.tools.map((step) => (
                <ToolStep key={step.id} step={step} />
              ))}
            </div>
          )}
          {m.text && (m.role === "user" ? <div className="whitespace-pre-wrap">{m.text}</div> : <Markdown text={m.text} />)}
        </div>
      )}
      {m.role !== "user" && m.text.trim().length > 0 && (
        <div className="mt-0.5 flex items-center gap-1">
          <AudioPlayer text={m.text} />
        </div>
      )}
    </div>
  );
}

/** What the assistant is saying and doing now. */
function Now({ writing }: { writing: Writing }) {
  return (
    <div className="w-full py-1 text-sm leading-relaxed text-foreground">
      {writing.tools.map((step) => (
        <ToolStep key={step.id} step={step} />
      ))}
      {writing.text && <StreamedText text={writing.text} />}
    </div>
  );
}

/** The agent waits for the person: the call it asks about, and yes or no. */
function Ask({ ask, onDecide }: { ask: AskView; onDecide: (approve: boolean) => Promise<void> }) {
  const [deciding, setDeciding] = useState(false);
  const decide = async (approve: boolean) => {
    setDeciding(true);
    await onDecide(approve);
    setDeciding(false);
  };
  return (
    <div className="rounded-lg border border-border bg-card px-4 py-3 text-sm">
      <p className="text-foreground">{ask.question}</p>
      <pre className="mt-2 max-h-40 overflow-auto rounded bg-code p-2 font-mono text-2xs text-code-foreground">
        {ask.tool} {JSON.stringify(ask.arguments, null, 2)}
      </pre>
      <div className="mt-3 flex justify-end gap-2">
        <Button size="md" variant="secondary" disabled={deciding} onClick={() => void decide(false)}>
          <X />
          <span>Refuse</span>
        </Button>
        <Button size="md" variant="primary" disabled={deciding} onClick={() => void decide(true)}>
          <Check />
          <span>Approve</span>
        </Button>
      </div>
    </div>
  );
}

/** Everything said in a conversation, what is being written now, and what was said and not read yet. */
export function Messages({ talk, onOpenFile }: { talk: ReturnType<typeof useConversation>; onOpenFile: (path: string) => void }) {
  const { detail, writing, sending } = talk;
  const bottom = useRef<HTMLDivElement | null>(null);
  const messages = detail?.messages;
  const read = useMemo(() => withAnswers((messages ?? []).filter((m) => !m.unread)), [messages]);
  const waiting: Shown[] = [
    ...withAnswers((messages ?? []).filter((m) => m.unread)),
    ...sending.map(({ id, text, files }) => ({ id, role: "user", text, files, tools: [] })),
  ];
  const now = writing && (writing.text || writing.tools.length > 0) ? writing : null;

  useEffect(() => {
    bottom.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages?.length, sending.length, writing?.text, writing?.tools.length, detail?.asks.length]);

  return (
    <div className="h-full overflow-y-auto px-4 py-6">
      <div className="mx-auto flex w-full max-w-chat flex-col gap-4">
        {read.map((m) => (
          <Message key={m.id} message={m} onOpenFile={onOpenFile} />
        ))}
        {now && <Now writing={now} />}
        {detail?.asks.map((ask) => (
          <Ask key={ask.id} ask={ask} onDecide={(approve) => talk.decide(ask.id, approve)} />
        ))}
        {waiting.map((m) => (
          <Message key={m.id} message={m} waits={Boolean(now)} onOpenFile={onOpenFile} />
        ))}
        {!now && (busy(detail?.state) || sending.length > 0) && <span className="py-1 text-xs text-muted">Thinking…</span>}
        {detail?.failure && sending.length === 0 && (
          <p className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger">{detail.failure}</p>
        )}
        <div ref={bottom} />
      </div>
    </div>
  );
}
