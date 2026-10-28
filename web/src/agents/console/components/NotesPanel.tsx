"use client";

import { useCallback, useEffect, useState } from "react";
import { Archive, Check, History, Loader2, Pin, PinOff, Plus, RotateCcw, Search, X } from "lucide-react";
import { Button, Input, Segmented, Select, cn } from "../../../design";
import { api } from "../lib/api";
import type { Note, NoteKind, SearchHit, Summary } from "../lib/api/notes";
import { reportError } from "../lib/report-error";

const KINDS: { kind: NoteKind; heading: string }[] = [
  { kind: "instruction", heading: "Instructions" },
  { kind: "task", heading: "Tasks" },
  { kind: "decision", heading: "Decisions" },
  { kind: "date", heading: "Dates" },
  { kind: "fact", heading: "Facts" },
  { kind: "file", heading: "Files" },
  { kind: "person", heading: "People" },
];
/** A recorded moment as the day it was in the zone the person had then (not the browser's). */
const day = (iso: string | null, zone: string) => {
  if (!iso) return "";
  try { return new Date(iso).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric", timeZone: zone }); } catch { return new Date(iso).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" }); }
};
const WHO = [{ value: "", label: "Anyone" }, { value: "person", label: "Me" }, { value: "agent", label: "The agent" }];

/**
 * What a conversation has to remember (its notes, kept up to date by a background writer and by the agent) and a search through everything
 * ever said in it, summaries or not. Notes are the person's too: they can add, pin, finish or drop one.
 */
export function NotesPanel({ threadId, agentName, onClose }: { threadId: string; agentName: string; onClose: () => void }) {
  const [tab, setTab] = useState<"notes" | "search">("notes");
  return (
    <aside className="fixed inset-0 z-40 flex flex-col bg-background lg:static lg:z-auto lg:w-96 lg:shrink-0 lg:border-l lg:border-border" aria-label="Notes and search">
      <div className="flex items-center gap-2 px-4 py-3">
        <h2 className="min-w-0 flex-1 truncate text-sm font-semibold text-foreground">{agentName}: notes and search</h2>
        <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
      <div className="px-4 pb-3">
        <Segmented label="Notes or search" value={tab} onChange={setTab} options={[{ value: "notes", label: "Notes" }, { value: "search", label: "Search" }]} />
      </div>
      <div className="scroll-area min-h-0 flex-1 px-4 pb-6">{tab === "notes" ? <Notes threadId={threadId} /> : <SearchTab threadId={threadId} />}</div>
    </aside>
  );
}

/** When the agent is working from a summary: how much it covers, what it says, and that every message is still there. */
function SummaryNote({ threadId }: { threadId: string }) {
  const [summary, setSummary] = useState<Summary | null>(null);
  useEffect(() => { void api.getSummary(threadId).then(setSummary, () => setSummary(null)); }, [threadId]);
  if (!summary) return null;
  return (
    <details className="rounded-lg bg-card px-3 py-2 text-sm">
      <summary className="cursor-pointer text-foreground">The first {summary.covers} of {summary.total} messages are summarized for the agent. Nothing was deleted.</summary>
      <p className="mt-2 whitespace-pre-wrap text-xs text-muted">{summary.text}</p>
    </details>
  );
}

function Notes({ threadId }: { threadId: string }) {
  const [notes, setNotes] = useState<Note[] | null>(null);
  const [kind, setKind] = useState<NoteKind>("fact");
  const [text, setText] = useState("");
  const [history, setHistory] = useState(false);
  const load = useCallback(() => api.getNotes(threadId, history).then(setNotes, (err) => reportError("Couldn't load the notes", err)), [threadId, history]);
  useEffect(() => { void load(); }, [load]);
  // The background writer adds notes while the conversation goes on.
  useEffect(() => { const id = setInterval(() => void load(), 15_000); return () => clearInterval(id); }, [load]);

  const change = async (note: Note, patch: Parameters<typeof api.changeNote>[1]) => {
    try { await api.changeNote(note.id, patch); await load(); } catch (err) { reportError("Couldn't change the note", err); }
  };
  const add = async () => {
    if (!text.trim()) return;
    try { await api.addNote(threadId, kind, text.trim()); setText(""); await load(); } catch (err) { reportError("Couldn't add the note", err); }
  };

  if (notes === null) return <p className="text-sm text-muted" aria-busy>Loading…</p>;
  return (
    <div className="space-y-5">
      <SummaryNote threadId={threadId} />
      {notes.length === 0 && <p className="text-sm text-muted">Nothing noted yet. The important points (what you ask for always, decisions, facts, tasks and dates) are kept here as the conversation goes on, with the day each was recorded. Notes are never deleted: a changed one is replaced and an old one is retired, and both stay in the history.</p>}
      <label className="flex cursor-pointer items-center gap-2 text-xs text-muted">
        <input type="checkbox" checked={history} onChange={(e) => setHistory(e.target.checked)} /> <History className="icon-free size-3.5" aria-hidden /> Show replaced and retired notes
      </label>
      {KINDS.map(({ kind: k, heading }) => {
        const group = notes.filter((n) => n.kind === k);
        if (group.length === 0) return null;
        return (
          <section key={k} aria-label={heading}>
            <h3 className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-muted">{heading}</h3>
            <ul className="space-y-1">
              {group.map((n) => (
                <li key={n.id} className="group flex items-start gap-2 rounded-lg px-1.5 py-1.5 hover:bg-card-hover">
                  {n.kind === "task" ? (
                    <button type="button" role="checkbox" aria-checked={n.status === "done"} aria-label={n.status === "done" ? "Mark as to do" : "Mark as done"} onClick={() => void change(n, { status: n.status === "done" ? "active" : "done" })}
                      className={cn("mt-0.5 grid size-4 shrink-0 cursor-pointer place-items-center rounded border border-border", n.status === "done" && "border-accent bg-accent text-accent-foreground")}>
                      {n.status === "done" && <Check className="icon-free size-3" strokeWidth={3} />}
                    </button>
                  ) : <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-muted" aria-hidden />}
                  <span className="min-w-0 flex-1">
                    <span className={cn("block text-sm text-foreground", (n.status === "done" || n.status === "retired" || n.status === "superseded" || n.status === "dismissed") && "text-muted", n.status !== "active" && n.status !== "done" && "line-through")}>{n.text}</span>
                    <span className="block text-xs text-muted" title={`Recorded in the time zone ${n.zone}`}>
                      {n.status === "superseded" ? `Replaced ${day(n.ended_at, n.zone)}` : n.status === "retired" ? `Retired ${day(n.ended_at, n.zone)}` : n.status === "dismissed" ? `Dismissed ${day(n.ended_at, n.zone)}` : `Noted ${day(n.effective_at, n.zone)}`}
                      {n.ended_reason && n.status !== "active" ? `: ${n.ended_reason}` : ""}
                      {n.basis === "inferred" ? " · inferred, not stated" : n.written_by === "person" ? " · you added this" : n.written_by === "agent" ? " · the agent kept this" : ""}
                      {n.source.length > 0 && ` · from message ${n.source.slice(0, 3).map((s) => `#${s}`).join(", ")}`}
                    </span>
                  </span>
                  <span className="flex shrink-0 gap-0.5 opacity-0 transition-opacity focus-within:opacity-100 group-hover:opacity-100">
                    {(n.status === "active" || n.status === "done") && <Button variant="ghost" size="icon" className="size-7" aria-label={n.pinned ? "Unpin note" : "Pin note"} onClick={() => void change(n, { pinned: !n.pinned })}>{n.pinned ? <PinOff className="icon-free size-3.5" /> : <Pin className="icon-free size-3.5" />}</Button>}
                    {(n.status === "active" || n.status === "done") && <Button variant="ghost" size="icon" className="size-7" aria-label="Retire note" title="Retire: it no longer applies (it stays in the history)" onClick={() => void change(n, { status: "retired", reason: "Retired by the person" })}><Archive className="icon-free size-3.5" /></Button>}
                    {(n.status === "retired" || n.status === "dismissed") && <Button variant="ghost" size="icon" className="size-7" aria-label="Bring note back" onClick={() => void change(n, { status: "active" })}><RotateCcw className="icon-free size-3.5" /></Button>}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        );
      })}
      <form className="flex items-center gap-2 border-t border-border pt-4" onSubmit={(e) => { e.preventDefault(); void add(); }}>
        <Select aria-label="Kind of note" className="w-28" value={kind} onValueChange={(v) => setKind(v as NoteKind)} options={KINDS.map((k) => ({ value: k.kind, label: k.heading.replace(/s$/, "") }))} />
        <Input aria-label="New note" value={text} maxLength={300} placeholder="Add a note" onChange={(e) => setText(e.target.value)} />
        <Button type="submit" variant="secondary" size="icon" aria-label="Add note" disabled={!text.trim()}><Plus /></Button>
      </form>
    </div>
  );
}

function SearchTab({ threadId }: { threadId: string }) {
  const [q, setQ] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [who, setWho] = useState("");
  const [found, setFound] = useState<{ items: SearchHit[]; total: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    if (!q.trim() && !from && !to) return;
    setBusy(true);
    try { setFound(await api.searchThread(threadId, q.trim(), { from, to, who })); } catch (err) { reportError("Couldn't search", err); } finally { setBusy(false); }
  };
  return (
    <div className="space-y-4">
      <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <div className="flex gap-2">
          <Input aria-label="Search the conversation" value={q} placeholder="Search everything said here" onChange={(e) => setQ(e.target.value)} />
          <Button type="submit" variant="secondary" size="icon" aria-label="Search" disabled={busy}>{busy ? <Loader2 className="animate-spin" /> : <Search />}</Button>
        </div>
        <div className="grid grid-cols-2 gap-2">
          <label className="space-y-1 text-xs text-muted">From<Input type="date" aria-label="From day" value={from} onChange={(e) => setFrom(e.target.value)} /></label>
          <label className="space-y-1 text-xs text-muted">To<Input type="date" aria-label="To day" value={to} onChange={(e) => setTo(e.target.value)} /></label>
        </div>
        <Select aria-label="Said by" className="w-full" value={who} onValueChange={setWho} options={WHO} />
      </form>
      {found && (
        found.items.length === 0 ? <p className="text-sm text-muted">Nothing here matches.</p> : (
          <>
            <p className="text-xs text-muted">{found.total} {found.total === 1 ? "message" : "messages"}, newest first</p>
            <ul className="space-y-2">
              {found.items.map((h) => (
                <li key={h.number} className="rounded-lg bg-card px-3 py-2">
                  <p className="text-xs text-muted">#{h.number} · {new Date(h.at).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })} · {h.who === "person" ? "You" : h.who === "agent" ? "The agent" : "Tool"}</p>
                  <p className="mt-0.5 text-sm text-foreground">{h.snippet}</p>
                </li>
              ))}
            </ul>
          </>
        )
      )}
    </div>
  );
}
