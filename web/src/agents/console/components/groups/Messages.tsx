"use client";

import { useState } from "react";
import { Ban, PauseCircle } from "lucide-react";
import { Button, Textarea, confirmAction } from "../../../../design";
import { BotMark } from "../../../../Avatar";
import { Bubble, MessageMenu, Quote, ReactionChips, Ticks, jumpToMessage, longPress, type Chip } from "../../../../chat/Bubble";
import { Day, Thread } from "../../../../chat/Thread";
import { clock, continues, newDay } from "../../../../format";
import type { GroupEntry, GroupMember } from "../../lib/api/groups";
import { Attachments } from "./Attachments";
import { GroupCard } from "./GroupCard";
import { receiptFor, receiptLine, tickFor } from "./receipts";
import { Markdown } from "./Markdown";
import { previewOf, splitMentions, typingLine } from "./text";

type Props = {
  /** Which group: a different one starts again at the end. */
  groupId: string;
  entries: GroupEntry[];
  /** Names of the members, to highlight when someone is addressed. */
  names: string[];
  typing: string[];
  /** The latest entry every agent has read; your messages up to it show as seen. */
  readByAll: number;
  /** Who is in the chat, and how far each person has got: for the ticks of your own messages. */
  members?: GroupMember[];
  readBy?: Record<string, number>;
  deliveredBy?: Record<string, number>;
  onReply: (entry: GroupEntry) => void;
  onReact: (entry: GroupEntry, emoji: string) => void;
  /** Change the text of your own message. */
  onEdit: (entry: GroupEntry, text: string) => Promise<void>;
  /** Take back your own message. */
  onDelete: (entry: GroupEntry) => Promise<void>;
  /** A button on a member's card: what it says, to be sent to that member in the group. */
  onCardAction?: (entry: GroupEntry, text: string) => void;
  /** A conversation you may read but not take part in: no actions, no ticks. */
  readOnly?: boolean;
};

const when = (entry: GroupEntry) => Date.parse(entry.at);

/** What was said in the group, oldest first, in the same messages as any other conversation. What only a group has (a member's card, editing and
 * taking back your own message, who has seen it) is added to those messages, not drawn a second way. */
export function Messages({ groupId, entries, names, typing, readByAll, members = [], readBy = {}, deliveredBy = {}, onReply, onReact, onEdit, onDelete, onCardAction, readOnly = false }: Props) {
  const [editing, setEditing] = useState<{ seq: number; text: string } | null>(null);
  const [menu, setMenu] = useState<number | null>(null);
  const bySeq = new Map(entries.map((e) => [e.seq, e]));
  const last = entries[entries.length - 1];

  const remove = async (entry: GroupEntry) => {
    if (!(await confirmAction({ title: "Delete this message?", description: "It is removed for everyone in the group, and cannot be brought back.", confirmLabel: "Delete", danger: true }))) return;
    try {
      await onDelete(entry);
    } catch {
      // already reported where it failed
    }
  };

  const chips = (entry: GroupEntry): Chip[] => {
    const byEmoji = new Map<string, NonNullable<GroupEntry["reactions"]>>();
    for (const r of entry.reactions ?? []) byEmoji.set(r.emoji, [...(byEmoji.get(r.emoji) ?? []), r]);
    return [...byEmoji].map(([emoji, who]) => ({ emoji, count: who.length, mine: who.some((r) => r.from_user), who: who.map((r) => r.sender).join(", ") }));
  };

  return (
    <Thread
      resetKey={groupId}
      count={entries.length}
      newestMine={!!last?.from_user}
      after={typing.length > 0 ? <p className="sub typing-line">{typingLine(typing)}</p> : undefined}
    >
      {entries.map((entry, i) => {
        const previous = entries[i - 1];
        const heading = (!previous || newDay(when(previous), when(entry))) && <Day at={when(entry)} />;
        if (entry.kind === "system") {
          return (
            <div key={entry.seq}>
              {heading}
              <p className="pill calm"><PauseCircle size={13} aria-hidden /> {entry.text}</p>
            </div>
          );
        }
        const mine = entry.from_user;
        const together = !!previous && previous.kind !== "system" && continues({ from: previous.sender_id, at: when(previous) }, { from: entry.sender_id, at: when(entry) });
        const quoted = entry.reply_to === null ? undefined : bySeq.get(entry.reply_to);
        const receipt = receiptFor(entry.seq, members, mine, readBy, deliveredBy, entry.sender_id);
        const tick = tickFor(receipt, entry.seq <= readByAll);
        const tickWords = receiptLine(receipt) || (tick === "seen" ? "Seen by everyone" : "Sent");
        const deleted = entry.deleted_at != null;
        const own = mine && !deleted && !readOnly;
        const isEditing = editing?.seq === entry.seq;
        const mineReaction = entry.reactions?.find((r) => r.from_user)?.emoji ?? "";
        const react = (emoji: string) => onReact(entry, emoji === mineReaction ? "" : emoji);
        return (
          <div key={entry.seq}>
            {heading}
            <Bubble
              mine={mine}
              together={together}
              seq={entry.seq}
              {...(!deleted && !isEditing && !readOnly ? longPress(() => setMenu(entry.seq)) : {})}
              options={!deleted && !isEditing && !readOnly && (
                <MessageMenu
                  open={menu === entry.seq}
                  onOpenChange={(open) => setMenu(open ? entry.seq : null)}
                  onReact={react}
                  onReply={() => onReply(entry)}
                  copy={entry.text || undefined}
                  onEdit={own ? () => setEditing({ seq: entry.seq, text: entry.text }) : undefined}
                  onDelete={own ? () => void remove(entry) : undefined}
                />
              )}
              who={!mine && !together && <>{entry.sender} {entry.sender_kind === "agent" && <BotMark />}</>}
              quote={quoted && <Quote who={quoted.sender} text={previewOf(quoted.text, quoted.attachments)} onJump={() => jumpToMessage(quoted.seq)} />}
              meta={<>
                {entry.edited_at && !deleted && "edited "}
                {clock(when(entry))}{" "}
                {mine && !readOnly && <Ticks status={tick === "seen" ? "read" : tick} label={tickWords} />}
              </>}
              reactions={!deleted && !readOnly && <ReactionChips items={chips(entry)} onToggle={(emoji, own) => onReact(entry, own ? "" : emoji)} />}
            >
              <Attachments files={entry.attachments} />
              {deleted && (
                <span className="text deleted"><Ban size={14} aria-hidden /> This message was deleted</span>
              )}
              {isEditing && (
                <div className="editing">
                  <Textarea
                    autoFocus
                    rows={2}
                    value={editing.text}
                    aria-label="Edit message"
                    onChange={(e) => setEditing({ seq: entry.seq, text: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === "Escape") setEditing(null);
                      if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && editing.text.trim()) {
                        e.preventDefault();
                        void onEdit(entry, editing.text.trim()).then(() => setEditing(null), () => undefined);
                      }
                    }}
                  />
                  <div className="actions">
                    <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>Cancel</Button>
                    <Button size="sm" variant="primary" disabled={!editing.text.trim() || editing.text.trim() === entry.text} onClick={() => void onEdit(entry, editing.text.trim()).then(() => setEditing(null), () => undefined)}>Save</Button>
                  </div>
                </div>
              )}
              {entry.text && !isEditing &&
                (mine ? (
                  <span className="text">
                    {splitMentions(entry.text, names).map((piece, k) => (piece.mention ? <strong key={k} className="mention">{piece.text}</strong> : <span key={k}>{piece.text}</span>))}
                  </span>
                ) : (
                  <Markdown>{entry.text}</Markdown>
                ))}
              {!mine && !deleted && entry.ui && <GroupCard ui={entry.ui} author={entry.sender} onSend={(text) => (readOnly ? undefined : onCardAction?.(entry, text))} />}
            </Bubble>
          </div>
        );
      })}
    </Thread>
  );
}
