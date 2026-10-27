import { PanelLeft, MessageSquare, Bell, CalendarClock, ChevronDown, ListChecks, Plus, Search, ShieldCheck, SquarePen, FileText, ChartColumn, ArrowUp, Menu as MenuIcon, X, Square } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Avatar } from "../Avatar";
import { Mark } from "../Mark";
import { Button, NavItem, cn } from "../design";
import type { Agent, Message, Thread } from "./api";
import { FakeAgentsApi } from "./fakeApi";

type View = "chat" | "scheduled" | "approvals" | "notifications";

const SUGGESTIONS = [
  { icon: FileText, text: "Summarize a document" },
  { icon: CalendarClock, text: "Schedule a daily briefing" },
  { icon: ListChecks, text: "Plan tasks to organise a birthday party" },
  { icon: ChartColumn, text: "Show a data visualisation" },
];

const consentKey = (id: string) => `chat.agent-consent.${id}`;
function allowed(id: string) { try { return localStorage.getItem(consentKey(id)) === "1"; } catch { return false; } }
function remember(id: string) { try { localStorage.setItem(consentKey(id), "1"); } catch { /* Consent still applies until this tab closes. */ } }

/** The Agents tab, laid out like the Loamz console: a sidebar of places and recent conversations, a welcome with starters,
 * and one composer. It runs on sample data until the agents server is connected (X13). */
export default function AgentsTab({ name = "You", email = "", onLeave }: { name?: string; email?: string; onLeave?: () => void }) {
  const [api] = useState(() => new FakeAgentsApi());
  const [agents, setAgents] = useState<Agent[]>([]);
  const [threads, setThreads] = useState<(Thread & { agent: string })[]>([]);
  const [thread, setThread] = useState<Thread | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [view, setView] = useState<View>("chat");
  const [query, setQuery] = useState("");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [consent, setConsent] = useState(false);
  const [menu, setMenu] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const [error, setError] = useState("");
  const stop = useRef(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const agent = agents[0] ?? null;

  const load = async () => {
    const list = await api.listAgents(); setAgents(list);
    const all = (await Promise.all(list.map(async (a) => (await api.listThreads(a.id)).map((t) => ({ ...t, agent: a.name }))))).flat();
    setThreads(all.sort((a, b) => b.updated - a.updated));
  };
  useEffect(() => { void load(); return () => { stop.current = true; }; }, []);
  useEffect(() => { log.current?.scrollTo({ top: log.current.scrollHeight }); }, [messages]);
  const shown = useMemo(() => threads.filter((t) => t.title.toLowerCase().includes(query.trim().toLowerCase())), [threads, query]);
  const pending = useMemo(() => messages.filter((m) => m.approval && m.approval.answer === undefined).length, [messages]);

  const open = async (t: Thread) => { setView("chat"); setThread(t); setMessages(await api.messages(t.id)); setMenu(false); setError(""); };
  const fresh = () => { setView("chat"); setThread(null); setMessages([]); setMenu(false); setError(""); requestAnimationFrame(() => input.current?.focus()); };

  const run = async (value: string) => {
    if (!agent) return;
    setBusy(true); stop.current = false; setError("");
    try {
      const t = thread ?? (await api.newThread(agent.id));
      setThread(t);
      const mine: Message = { id: "sending-user", role: "you", text: value };
      const reply: Message = { id: "sending-reply", role: "agent", text: "" };
      setMessages((old) => [...old, mine, reply]);
      for await (const event of api.send(t.id, value)) {
        if (stop.current) break;
        if (event.type === "text") reply.text += event.delta;
        if (event.type === "step") reply.step = event.label;
        if (event.type === "approval") reply.approval = { id: event.id, title: event.title, detail: event.detail };
        setMessages((old) => old.map((m) => (m.id === "sending-reply" ? { ...reply } : m)));
      }
      setMessages(await api.messages(t.id));
      await load();
    } catch { setError("That did not send. Please try again."); }
    finally { setBusy(false); }
  };
  const submit = () => {
    const value = text.trim();
    if (!value || busy || !agent) return;
    if (!allowed(agent.id)) { setConsent(true); return; }
    setText(""); void run(value);
  };
  const answer = async (id: string, yes: boolean) => { try { await api.answerApproval(id, yes); if (thread) setMessages(await api.messages(thread.id)); } catch { setError("That choice could not be saved."); } };

  const rail = collapsed && !menu;
  const sidebar = (
    <aside aria-label="Conversations" className={cn("flex h-full w-full flex-col gap-3 border-r border-border bg-sidebar p-3", rail ? "sm:w-14 sm:items-center sm:px-2" : "sm:w-72 sm:shrink-0")}>
      <div className={cn("flex items-center gap-2", rail ? "sm:flex-col" : "justify-between")}>
        <Button variant="ghost" size="icon" aria-label="Back to chats" title="Back to chats" onClick={onLeave}><Mark size={20} /></Button>
        {!rail && <strong className="flex-1 truncate text-sm font-semibold text-foreground">Agents</strong>}
        <Button size="icon" variant="ghost" className="hidden sm:inline-flex" aria-label={rail ? "Expand sidebar" : "Collapse sidebar"} onClick={() => setCollapsed((v) => !v)}><PanelLeft /></Button>
        <Button size="icon" variant="ghost" className="sm:hidden" aria-label="Close menu" onClick={() => setMenu(false)}><X /></Button>
      </div>
      <nav aria-label="Agents" className="flex flex-col gap-0.5">
        {([[SquarePen, "New chat", view === "chat" && !thread, fresh, 0], [CalendarClock, "Scheduled", view === "scheduled", () => { setView("scheduled"); setMenu(false); }, 0], [ShieldCheck, "Approvals", view === "approvals", () => { setView("approvals"); setMenu(false); }, pending], [Bell, "Notifications", view === "notifications", () => { setView("notifications"); setMenu(false); }, 0]] as const).map(([Icon, label, active, go, badge]) => rail ? (
          <Button key={label} variant="ghost" size="icon" className={cn(active && "bg-accent/12 text-accent")} aria-label={label} title={label} aria-current={active ? "page" : undefined} onClick={go}><Icon /></Button>
        ) : <NavItem key={label} icon={Icon} active={active} badge={badge} onClick={go}>{label}</NavItem>)}
        {!rail && onLeave && <NavItem icon={MessageSquare} onClick={onLeave}>Back to chats</NavItem>}
      </nav>
      {!rail && (<>
      <label className="relative block">
        <span className="sr-only">Search threads</span>
        <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-muted" aria-hidden />
        <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search threads" className="h-control-lg w-full rounded-lg border border-border bg-background/50 pl-9 pr-3 text-sm text-foreground placeholder:text-muted focus-visible:outline-2 focus-visible:outline-accent" />
      </label>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <p className="px-2 pb-1 text-2xs font-semibold uppercase tracking-wider text-muted">Recents</p>
        {shown.length === 0 ? <p className="px-2 py-6 text-center text-xs text-muted">No conversations yet</p> : (
          <ul className="flex flex-col gap-0.5">{shown.map((t) => (
            <li key={t.id}><NavItem active={view === "chat" && thread?.id === t.id} onClick={() => void open(t)}><span className="block truncate">{t.title}</span></NavItem></li>
          ))}</ul>
        )}
      </div>
      <div className="grid gap-2" aria-label="Limits">
        {[["Daily limit", "58 of 60 messages left", "per day", 97], ["Document limit", "20 of 20 documents left", "per day", 100]].map(([label, left, per, pct]) => (
          <div key={label as string} className="rounded-lg border border-border bg-card px-3 py-2">
            <div className="flex items-center justify-between text-2xs"><span className="font-semibold uppercase tracking-wider text-muted">{label}</span><span className="text-muted">Sample data</span></div>
            <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-border"><div className="h-full rounded-full bg-success" style={{ width: `${pct}%` }} /></div>
            <div className="mt-1 flex justify-between text-2xs text-muted"><span>{left}</span><span>{per}</span></div>
          </div>
        ))}
      </div>
      </>)}
      {rail && <span className="flex-1" />}
      <div className={cn("flex items-center gap-2.5 rounded-lg px-1 pt-1", rail && "justify-center px-0")}>
        <Avatar name={name} size={32} />
        {!rail && <div className="min-w-0 flex-1"><p className="truncate text-sm font-medium text-foreground">{name}</p>{email && <p className="truncate text-xs text-muted">{email}</p>}</div>}
      </div>
    </aside>
  );

  const composer = (
    <div className="mx-auto w-full max-w-chat px-3 pb-3 sm:px-6">
      {consent && agent && (
        <div role="alertdialog" aria-label={`Use ${agent.name}?`} className="mb-2 rounded-xl border border-border bg-card p-3 text-sm">
          <p className="font-medium text-foreground">Use {agent.name}?</p>
          <p className="mt-1 text-xs text-muted">Loamz runs this agent. It can read the text you send here, and the model provider receives it. Agent conversations are not end-to-end encrypted. This preview sends nothing anywhere.</p>
          <div className="mt-2 flex gap-2"><Button variant="primary" size="md" onClick={() => { remember(agent.id); setConsent(false); const v = text.trim(); if (v) { setText(""); void run(v); } }}>Allow</Button><Button onClick={() => setConsent(false)}>Not now</Button></div>
        </div>
      )}
      <form onSubmit={(e) => { e.preventDefault(); submit(); }} className="rounded-2xl border border-border bg-card p-2 shadow-sm focus-within:border-accent/60">
        <label htmlFor="agent-input" className="sr-only">Message</label>
        <textarea id="agent-input" ref={input} rows={1} value={text} disabled={busy} placeholder="Ask anything" onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); submit(); } }}
          className="max-h-40 min-h-control-lg w-full resize-none bg-transparent px-2 py-2 text-sm text-foreground placeholder:text-muted focus:outline-none" />
        <div className="flex items-center gap-1">
          <Button size="icon" variant="ghost" aria-label="Add a file" disabled><Plus /></Button>
          <span className="flex-1" />
          <Button variant="ghost" size="md" aria-label="Model: GPT-5.4 mini" disabled className="gap-1 text-muted">GPT-5.4 mini <ChevronDown /></Button>
          {busy ? <Button size="icon" variant="primary" className="rounded-full" aria-label="Stop" onClick={() => { stop.current = true; }}><Square /></Button>
            : <Button type="submit" size="icon" variant="primary" className="rounded-full" aria-label="Send" disabled={!text.trim()}><ArrowUp /></Button>}
        </div>
      </form>
      <p className="mt-2 text-center text-2xs text-muted">AI can make mistakes. Verify important information.</p>
    </div>
  );

  const empty = (title: string, hint: string) => (
    <div className="grid flex-1 place-content-center gap-1 p-6 text-center"><p className="text-sm font-medium text-foreground">{title}</p><p className="text-xs text-muted">{hint}</p></div>
  );

  const main = (
    <section aria-label="Agent chat" className="flex min-w-0 flex-1 flex-col bg-background">
      <header className="flex h-control-lg items-center gap-2 border-b border-border px-3 sm:hidden">
        <Button size="icon" variant="ghost" aria-label="Open menu" onClick={() => setMenu(true)}><MenuIcon /></Button>
        <strong className="text-sm">{thread?.title ?? "New chat"}</strong>
      </header>
      {view === "scheduled" ? empty("Nothing scheduled yet", "Ask an agent to do something every morning or every week, and it appears here.")
        : view === "notifications" ? empty("You are all caught up", "Things agents want you to know show up here.")
        : view === "approvals" ? empty(pending ? `${pending} waiting for you` : "Nothing needs your approval", "When an agent wants to do something that needs your yes, you answer it here.")
        : !thread && messages.length === 0 ? (
          <div className="flex flex-1 flex-col overflow-y-auto">
            <div className="m-auto grid w-full max-w-2xl justify-items-center gap-5 px-4 py-10">
              <Mark size={44} />
              <div className="text-center"><h1 className="text-2xl font-semibold tracking-tight text-foreground">How can I help you today?</h1><p className="mt-1 text-sm text-muted">Ask me anything and I will keep the working area clean and focused.</p></div>
              <div className="grid w-full gap-2 sm:grid-cols-2">{SUGGESTIONS.map((s) => (
                <button key={s.text} type="button" onClick={() => { setText(s.text); input.current?.focus(); }} className="flex h-control-lg items-center gap-2.5 rounded-xl border border-border bg-card px-3 text-left text-sm text-muted transition-colors hover:bg-card-hover hover:text-foreground"><s.icon className="shrink-0" aria-hidden /><span className="truncate">{s.text}</span></button>
              ))}</div>
              <div className="grid justify-items-center gap-2"><p className="text-2xs font-semibold uppercase tracking-wider text-muted">Apps</p><button type="button" onClick={() => { setText("Help me manage my tasks"); input.current?.focus(); }} className="h-control-sm rounded-full border border-border bg-card px-3 text-xs text-muted transition-colors hover:bg-card-hover hover:text-foreground">manage tasks</button></div>
            </div>
          </div>
        ) : (
          <div ref={log} role="log" aria-label="Messages" aria-live="polite" className="flex-1 overflow-y-auto">
            <div className="mx-auto flex w-full max-w-chat flex-col gap-4 px-3 py-6 sm:px-6">
              {messages.map((m) => m.role === "you" ? (
                <div key={m.id} className="ml-auto max-w-[85%] whitespace-pre-wrap rounded-2xl bg-card-hover px-3.5 py-2 text-sm text-foreground">{m.text}</div>
              ) : (
                <div key={m.id} className="flex max-w-[92%] flex-col gap-2 text-sm text-foreground">
                  {m.step && <p className="text-xs text-muted">{m.step}</p>}
                  {m.text && <p className="whitespace-pre-wrap leading-relaxed">{m.text}</p>}
                  {m.approval && (
                    <div className="rounded-xl border border-border bg-card p-3"><p className="font-medium">{m.approval.title}</p><p className="mt-0.5 text-xs text-muted">{m.approval.detail}</p>
                      {m.approval.answer === undefined ? <div className="mt-2 flex gap-2"><Button variant="primary" onClick={() => void answer(m.approval!.id, true)}>Approve</Button><Button onClick={() => void answer(m.approval!.id, false)}>Decline</Button></div>
                        : <p className="mt-2 text-xs text-muted">{m.approval.answer ? "Approved" : "Declined"}</p>}
                    </div>
                  )}
                </div>
              ))}
              {error && <p role="alert" className="text-xs text-danger">{error}</p>}
            </div>
          </div>
        )}
      {view === "chat" && composer}
    </section>
  );

  return (
    <div className={cn("agents-console flex h-full min-h-0 w-full")}>
      <div className={cn("sm:flex", menu ? "fixed inset-0 z-30 flex bg-sidebar" : "hidden")}>{sidebar}</div>
      {main}
    </div>
  );
}
