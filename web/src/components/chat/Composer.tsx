import { useEffect, useState, type ReactNode, type RefObject } from "react";
import { ArrowUp, Square } from "lucide-react";
import { AttachButton, PickedChips, addPicked } from "./ConversationFiles";
import { VoiceRecorder } from "./VoiceRecorder";

/** The box grows with its text up to this many pixels. */
const TALLEST = 192;

const ROUND_BUTTON =
  "loamz-press flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-full bg-accent-2 text-accent-2-foreground";

interface ComposerProps {
  boxRef: RefObject<HTMLTextAreaElement | null>;
  /** Files of the last message are still on their way: nothing more can be sent yet. */
  uploading: boolean;
  /** There is an answer to stop. */
  answering: boolean;
  /** `false` when it was not taken; what was written then comes back into the box. */
  onSend: (text: string, files: File[]) => Promise<boolean>;
  onStop: () => void;
  /** Above the text. */
  above?: ReactNode;
  /** Beside the buttons. */
  children?: ReactNode;
}

/** The message box: the text on top; attach, what the page puts beside it, speech and send underneath. */
export function Composer({ boxRef, uploading, answering, onSend, onStop, above, children }: ComposerProps) {
  const [draft, setDraft] = useState("");
  const [picked, setPicked] = useState<File[]>([]);
  const hasMessage = Boolean(draft.trim()) || picked.length > 0;

  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${Math.min(box.scrollHeight, TALLEST)}px`;
  }, [boxRef, draft]);

  const submit = async () => {
    if (!hasMessage || uploading) return;
    const text = draft.trim();
    const files = picked;

    setDraft("");
    setPicked([]);
    if (await onSend(text, files)) return;

    // Nothing was said after all; what was typed meanwhile stays.
    setDraft((now) => now || text);
    setPicked((now) => (now.length > 0 ? now : files));
  };

  const addSpoken = (spoken: string) => {
    const text = spoken.trim();
    if (text) setDraft((before) => (before.trim() ? `${before.trimEnd()} ${text}` : text));
    boxRef.current?.focus();
  };

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      className="mx-auto flex w-full max-w-chat flex-col rounded-xl bg-card px-3 py-2 shadow-md"
    >
      {above}
      <PickedChips files={picked} onRemove={(i) => setPicked((all) => all.filter((_, n) => n !== i))} />
      <textarea
        ref={boxRef}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onPaste={(e) => {
          const pasted = Array.from(e.clipboardData.files);
          if (pasted.length === 0) return;
          e.preventDefault();
          setPicked((all) => addPicked(all, pasted));
        }}
        onKeyDown={(e) => {
          // Enter sends, Shift+Enter is a new line; not while an input method is composing.
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void submit();
          }
        }}
        rows={1}
        placeholder="Ask anything"
        aria-label="Message"
        className="max-h-48 w-full resize-none overflow-y-auto bg-transparent px-2 py-2.5 text-[15px] text-foreground outline-none placeholder:text-muted"
      />
      <div className="flex items-center gap-1.5 px-1 pb-0.5 pt-0.5">
        <AttachButton onFiles={(more) => setPicked((all) => addPicked(all, more))} />
        <div className="ml-auto flex min-w-0 items-center gap-1.5">
          {children}
          <VoiceRecorder disabled={uploading} onTranscript={addSpoken} />
          {answering && !hasMessage ? (
            <button type="button" onClick={onStop} aria-label="Stop" className={ROUND_BUTTON}>
              <Square className="size-3.5" />
            </button>
          ) : (
            <button
              type="submit"
              disabled={!hasMessage || uploading}
              aria-label="Send"
              className={`${ROUND_BUTTON} disabled:cursor-not-allowed disabled:opacity-40`}
            >
              <ArrowUp className="size-5" />
            </button>
          )}
        </div>
      </div>
    </form>
  );
}
