import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../Icon";
import { dayLabel } from "../format";

/** The scrolling list of every conversation: it stays at the newest message while you are there, counts what arrives while you read further
 * up, and offers the way back down. Pictures and previews that finish loading later do not move you. */
export function Thread({ resetKey, count, newestMine, label = "Messages", className, before, children, after }: {
  /** A different conversation: start again at the end. */
  resetKey: string;
  /** How many messages there are; more than before means something arrived. */
  count: number;
  /** The newest message is yours: always go to it. */
  newestMine: boolean;
  label?: string;
  /** Extra classes for the scrolling area (a conversation that fills the pane). */
  className?: string;
  /** Above the first message (the note about encryption). */
  before?: ReactNode;
  children: ReactNode;
  /** Below the last message (who is typing). */
  after?: ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const stuck = useRef(true);
  const seen = useRef(count);
  const [away, setAway] = useState(0);

  const toEnd = useCallback((smooth = false) => {
    const el = list.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: smooth && !window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "smooth" : "auto" });
  }, []);

  useLayoutEffect(() => {
    if (stuck.current || newestMine) {
      toEnd();
      setAway(0);
    } else {
      setAway((n) => n + Math.max(0, count - seen.current));
    }
    seen.current = count;
  }, [count, newestMine, toEnd]);

  useEffect(() => {
    setAway(0);
    stuck.current = true;
    seen.current = count;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a different conversation starts again
  }, [resetKey]);

  useEffect(() => {
    const node = content.current;
    if (!node || !("ResizeObserver" in window)) return;
    const watcher = new ResizeObserver(() => { if (stuck.current) toEnd(); });
    watcher.observe(node);
    return () => watcher.disconnect();
  }, [toEnd]);

  return (
    <div className="stage">
      <div
        className={className ? `messages ${className}` : "messages"} ref={list} role="log" aria-live="polite" aria-label={label}
        onScroll={(e) => {
          const el = e.currentTarget;
          stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
          if (stuck.current) setAway(0);
        }}
      >
        <div ref={content} className="thread-content">
          {before}
          {children}
          {after}
        </div>
      </div>
      {away > 0 && (
        <button className="jump" onClick={() => toEnd(true)} aria-label={`${away} new ${away === 1 ? "message" : "messages"}, jump to the latest`}>
          <span className="badge">{away}</span> <Icon name="down" size={20} />
        </button>
      )}
    </div>
  );
}

/** The heading above a run of messages from one day. */
export function Day({ at }: { at: number }) {
  return <p className="day"><span>{dayLabel(at)}</span></p>;
}
