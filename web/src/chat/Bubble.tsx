import { forwardRef, type HTMLAttributes, type ReactNode } from "react";
import { Pencil, Trash2 } from "lucide-react";
import { Button, Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../design";
import { Icon } from "../Icon";

/** The pieces every conversation is made of, whoever it is with: a person, an agent, or a group of both. A conversation gives them its messages and
 * what only it has (an agent's tool steps, a member's card, an edit box) goes in as children; nothing here knows which kind it is in. */

/** The reactions a tap away. */
export const QUICK = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/** Pending: a clock. Stored by the server: one tick. Received by their device: two. Seen: two, in blue. */
export type Delivery = "pending" | "sent" | "delivered" | "read";

export function Ticks({ status, label }: { status: Delivery; label?: string }) {
  if (status === "pending") return <><Icon name="clock" size={13} /><span className="sr">Sending</span></>;
  return (
    <>
      <span className={`ticks ${status}`}><Icon name={status === "sent" ? "check" : "checks"} size={status === "sent" ? 15 : 19} /></span>
      <span className="sr">{label ?? (status === "read" ? "Read" : status === "delivered" ? "Delivered" : "Sent")}</span>
    </>
  );
}

type BubbleProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  mine?: boolean;
  /** The same sender as the message above: no name, closer together. */
  together?: boolean;
  /** A line that says what happened rather than what someone said. */
  note?: boolean;
  seq?: number;
  /** The sender's name, above the text: shown where it is not clear from the header (a group). */
  who?: ReactNode;
  /** The message this one answers. */
  quote?: ReactNode;
  /** The `more` button and its menu, at the top right. */
  options?: ReactNode;
  /** The time and the ticks, below. */
  meta?: ReactNode;
  reactions?: ReactNode;
  children?: ReactNode;
};

/** One message. The look (shape, colour, width, the options button on hover) is all in the `.bubble` styles, so every conversation has it. */
export const Bubble = forwardRef<HTMLDivElement, BubbleProps>(function Bubble(
  { mine, together, note, seq, who, quote, options, meta, reactions, className, children, ...rest },
  ref,
) {
  const classes = ["bubble", mine && "mine", together && "together", note && "note", className].filter(Boolean).join(" ");
  return (
    <div ref={ref} className={classes} data-seq={seq} {...rest}>
      {options}
      {who && <span className="who">{who}</span>}
      {quote}
      {children}
      {meta && <span className="meta">{meta}</span>}
      {reactions}
    </div>
  );
});

/** The message a reply answers, above the reply; tapping it goes to that message. */
export function Quote({ who, text, onJump }: { who: ReactNode; text: string; onJump?: () => void }) {
  return (
    <button type="button" className="quote" onClick={onJump}>
      <strong>{who}</strong>
      <span className="clip">{text}</span>
    </button>
  );
}

export type Chip = { emoji: string; count: number; mine: boolean; who?: string };

/** The reactions on a message, one chip per emoji with how many chose it; yours is marked, and tapping a chip chooses it or takes yours back. */
export function ReactionChips({ items, onToggle }: { items: Chip[]; onToggle: (emoji: string, mine: boolean) => void }) {
  if (items.length === 0) return null;
  return (
    <span className="reactions">
      {items.map((r) => (
        <button
          key={r.emoji}
          type="button"
          className={r.mine ? "mine" : ""}
          title={r.who}
          aria-label={`${r.emoji} ${r.count}${r.who ? ` from ${r.who}` : ""}${r.mine ? ", yours. Tap to take it back" : ""}`}
          onClick={() => onToggle(r.emoji, r.mine)}
        >
          {r.emoji}{r.count > 1 ? ` ${r.count}` : ""}
        </button>
      ))}
    </span>
  );
}

/** What you can do to a message: react, reply, copy and, on your own where the conversation allows it, edit or delete. */
export function MessageMenu({ open, onOpenChange, onReact, onReply, copy, onEdit, onDelete }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onReact: (emoji: string) => void;
  onReply: () => void;
  /** The text to copy; nothing to copy hides the item. */
  copy?: string;
  onEdit?: () => void;
  onDelete?: () => void;
}) {
  return (
    <Menu open={open} onOpenChange={onOpenChange}>
      <MenuTrigger asChild><Button variant="ghost" size="icon" className="more" aria-label="Message options"><Icon name="down" size={20} /></Button></MenuTrigger>
      <MenuContent align="end" aria-label="Message options">
        <div className="message-quick">
          {QUICK.map((e) => <MenuItem key={e} aria-label={`React ${e}`} onSelect={() => onReact(e)}>{e}</MenuItem>)}
        </div>
        <MenuSeparator />
        <MenuItem onSelect={onReply}><Icon name="reply" size={20} /> Reply</MenuItem>
        {copy && <MenuItem onSelect={() => void navigator.clipboard?.writeText(copy).catch(() => undefined)}><Icon name="copy" size={20} /> Copy</MenuItem>}
        {onEdit && <MenuItem onSelect={onEdit}><Pencil size={20} /> Edit</MenuItem>}
        {onDelete && <MenuItem onSelect={onDelete}><Trash2 size={20} /> Delete</MenuItem>}
      </MenuContent>
    </Menu>
  );
}

/** Scrolls to a message by its number and marks it for a moment. */
export function jumpToMessage(seq: number): void {
  const el = document.querySelector<HTMLElement>(`[data-seq="${seq}"]`);
  if (!el) return;
  el.scrollIntoView({ block: "center", behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  el.classList.add("flash");
  setTimeout(() => el.classList.remove("flash"), 1200);
}

let pressTimer: ReturnType<typeof setTimeout> | null = null;
const stopPress = () => { if (pressTimer) clearTimeout(pressTimer); pressTimer = null; };

/** A long press on a touch screen opens the options, as a right click would. One finger at a time, so one timer is enough. */
export function longPress(open: () => void) {
  return {
    onPointerDown: (e: React.PointerEvent) => { if (e.pointerType === "touch") { stopPress(); pressTimer = setTimeout(open, 450); } },
    onPointerUp: stopPress,
    onPointerMove: stopPress,
    onPointerCancel: stopPress,
  };
}
