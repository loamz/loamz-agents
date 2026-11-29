import { useEffect, useLayoutEffect, useRef, useState, type ChangeEvent, type ReactNode, type RefObject, type TextareaHTMLAttributes } from "react";
import { Button } from "./design";
import { EmojiPicker } from "./EmojiPicker";
import { enterSends } from "./flags";
import { Icon } from "./Icon";

/** The message box of every chat, with a person or with an agent: emoji, attach, the text, and one button that is the microphone
 * (or a voice note) while it is empty and send once there is text. Callers put their own button in `action` and keep the form around it. */
export function Composer({
  value,
  onValue,
  boxRef,
  pickerRef,
  onPick,
  placeholder = "Type a message",
  textareaProps,
  action,
  attachDisabled = false,
}: {
  value: string;
  /** Used when an emoji is picked. */
  onValue: (text: string) => void;
  boxRef: RefObject<HTMLTextAreaElement | null>;
  pickerRef: RefObject<HTMLInputElement | null>;
  /** Files chosen with the attach button. */
  onPick: (e: ChangeEvent<HTMLInputElement>) => void;
  placeholder?: string;
  /** Everything else the text box needs (its id, change and key handlers, and so on). */
  textareaProps: TextareaHTMLAttributes<HTMLTextAreaElement>;
  action: ReactNode;
  attachDisabled?: boolean;
}) {
  const [emoji, setEmoji] = useState(false);
  const wanted = useRef<number | null>(null);

  /** Sizes the box to its text, up to six lines, and shows a scrollbar only when it overflows. */
  useLayoutEffect(() => {
    const el = boxRef.current;
    if (!el) return;
    el.style.height = "auto";
    const full = el.scrollHeight;
    el.style.height = `${Math.min(full, 140)}px`;
    el.style.overflowY = full > 140 ? "auto" : "hidden";
  }, [value, boxRef]);

  // After an emoji goes in, the cursor belongs after it.
  useEffect(() => {
    if (wanted.current === null) return;
    const at = wanted.current;
    wanted.current = null;
    boxRef.current?.focus();
    boxRef.current?.setSelectionRange(at, at);
  }, [value, boxRef]);

  const insert = (e: string) => {
    const el = boxRef.current;
    const start = el?.selectionStart ?? value.length;
    const end = el?.selectionEnd ?? value.length;
    wanted.current = start + e.length;
    onValue(value.slice(0, start) + e + value.slice(end));
  };

  return (
    <>
      {emoji && <EmojiPicker onPick={insert} onClose={() => setEmoji(false)} />}
      <div className="composer-bar">
        {/* The field is one pill: the emoji at its start, the attach button at its end. The microphone (or send) is its own round button beside it. */}
        <div className="composer-card">
          <Button variant="ghost" size="icon" type="button" data-emoji-toggle aria-label="Emoji" aria-expanded={emoji} onClick={() => setEmoji((v) => !v)}><Icon name="smile" size={22} /></Button>
          <label htmlFor={textareaProps.id ?? "msg"} className="sr">Message</label>
          <textarea id="msg" ref={boxRef} rows={1} value={value} placeholder={placeholder} autoComplete="off" enterKeyHint={enterSends() ? "send" : "enter"} {...textareaProps} />
          <input ref={pickerRef} type="file" multiple hidden onChange={onPick} />
          <Button variant="ghost" size="icon" type="button" aria-label="Send a photo or file" disabled={attachDisabled} onClick={() => pickerRef.current?.click()}><Icon name="clip" size={22} /></Button>
        </div>
        {action}
      </div>
    </>
  );
}
