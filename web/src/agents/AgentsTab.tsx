import { useEffect, useRef, useState } from "react";
import { Avatar, BotBadge } from "../Avatar";
import { getFlag, setFlag } from "../flags";
import { Icon } from "../Icon";
import type { Agent, Approval, Message, Thread } from "./api";
import { FakeAgentsApi } from "./fakeApi";

function allowed(id: string) { try { return localStorage.getItem(`chat.agent-consent.${id}`) === "1"; } catch { return false; } }
function remember(id: string) { try { localStorage.setItem(`chat.agent-consent.${id}`, "1"); } catch { /* Consent still applies until this tab closes. */ } }

export default function AgentsTab() {
  const [api] = useState(() => new FakeAgentsApi());
  const [demo, setDemo] = useState(() => getFlag("agents-demo"));
  const [agents, setAgents] = useState<Agent[]>([]);
  const [threads, setThreads] = useState<Thread[]>([]);
  const [agent, setAgent] = useState<Agent | null>(null);
  const [thread, setThread] = useState<Thread | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [pending, setPending] = useState<{ agent: Agent; thread: Thread; approval: Approval }[]>([]);
  const [consent, setConsent] = useState<Agent | null>(null);
  const [remove, setRemove] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [error, setError] = useState("");
  const stop = useRef(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const detailTitle = useRef<HTMLHeadingElement>(null);
  const listTitle = useRef<HTMLHeadingElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const sessionConsents = useRef(new Set<string>());
  const refresh = async () => {
    const list = await api.listAgents(); setAgents(list);
    const nested = await Promise.all(list.map(async (a) => Promise.all((await api.listThreads(a.id)).map(async (t) => ({ agent: a, thread: t, messages: await api.messages(t.id) })))));
    setPending(nested.flat().flatMap(({ agent: a, thread: t, messages: ms }) => ms.filter((m) => m.approval && m.approval.answer === undefined).map((m) => ({ agent: a, thread: t, approval: m.approval! }))));
  };
  useEffect(() => { if (demo) void refresh(); return () => { stop.current = true; }; }, [demo]);
  useEffect(() => { if ((consent || remove) && !dialog.current?.open) dialog.current?.showModal(); }, [consent, remove]);
  const closeDialog = (restore = true) => { setConsent(null); setRemove(false); if (restore) requestAnimationFrame(() => returnFocus.current?.focus()); };
  useEffect(() => { if (agent) detailTitle.current?.focus(); }, [agent?.id, thread?.id]);
  const selectAgent = async (next: Agent) => { setAgent(next); setThread(null); setMessages([]); setThreads(await api.listThreads(next.id)); };
  const openAgent = (next: Agent) => {
    returnFocus.current = document.activeElement as HTMLElement;
    if (!allowed(next.id) && !sessionConsents.current.has(next.id)) setConsent(next);
    else void selectAgent(next);
  };
  const openThread = async (next: Thread) => { setThread(next); setMessages(await api.messages(next.id)); setError(""); };
  const createThread = async () => { if (!agent) return; const next = await api.newThread(agent.id); setThreads(await api.listThreads(agent.id)); await openThread(next); };
  const send = async () => {
    if (!thread || !text.trim() || busy) return;
    const value = text.trim(); setText(""); setBusy(true); stop.current = false; setAnnouncement(""); setError("");
    const mine: Message = { id: "sending-user", role: "you", text: value };
    const reply: Message = { id: "sending-reply", role: "agent", text: "" };
    setMessages((old) => [...old, mine, reply]);
    try {
      for await (const event of api.send(thread.id, value)) {
        if (stop.current) break;
        if (event.type === "text") reply.text += event.delta;
        if (event.type === "step") reply.step = event.label;
        if (event.type === "approval") reply.approval = { id: event.id, title: event.title, detail: event.detail };
        setMessages((old) => [...old.slice(0, -1), { ...reply }]);
      }
      if (!stop.current) setAnnouncement(`Reply from ${agent?.name}: ${reply.text}`);
      setMessages(await api.messages(thread.id)); const updated = await api.listThreads(thread.agentId); setThreads(updated); setThread(updated.find((item) => item.id === thread.id) ?? thread); await refresh();
    } catch { setError("Could not send that. Please try again."); }
    finally { setBusy(false); }
  };
  const answer = async (id: string, yes: boolean) => {
    if (!thread) return;
    try { await api.answerApproval(id, yes); setMessages(await api.messages(thread.id)); await refresh(); }
    catch { setError("Could not save that choice. Please try again."); }
  };
  if (!demo) return <section className="empty" aria-labelledby="helpers-title"><Icon name="agents" size={28} /><h1 id="helpers-title">No helpers yet</h1><p>Helpers join your chats when you ask them to.</p><button className="btn" disabled>Add a helper</button><details className="agents-demo-switch"><summary>Preview</summary><button className="linkish" onClick={() => { setFlag("agents-demo", true); setDemo(true); }}>Try the Agents demo</button></details></section>;
  return <section className="agents-page" data-open={thread ? "thread" : agent ? "agent" : "list"}>
    <div className="agents-list">
      <header className="agents-header"><h1 ref={listTitle} tabIndex={-1}>Agents</h1><span className="hint">Demo</span></header>
      <p className="hint agents-intro">These examples reset when you leave this tab. Nothing is sent to an AI provider.</p>
      {pending.length > 0 && <section className="agents-needs" aria-label="Needs you"><strong>Needs you</strong>{pending.map(({ agent: a, thread: t, approval }) => <button key={approval.id} disabled={busy} onClick={() => { void selectAgent(a).then(() => openThread(t)); }}>{a.name}: {approval.title}</button>)}</section>}
      <nav aria-label="Agents">{agents.map((a) => <button className="agents-row" key={a.id} disabled={busy} aria-current={agent?.id === a.id ? "page" : undefined} onClick={() => openAgent(a)}><Avatar name={a.name} bot /><span className="grow"><strong>{a.name}</strong> <BotBadge /><span className="hint">{a.description}</span><span className="hint">{a.activity}</span></span><Icon name="chevron" size={18} /></button>)}</nav>
      {!agents.length && <p className="hint">No agents in this demo.</p>}
      {agent && thread && <div className="agents-sidebar-threads"><h2>{agent.name} threads</h2><button className="btn" disabled={busy} onClick={() => void createThread()}>New thread</button>{threads.map((t) => <button key={t.id} className="agents-thread-row" aria-current={thread.id === t.id ? "page" : undefined} disabled={busy} onClick={() => void openThread(t)}>{t.title}</button>)}</div>}
    </div>
    <div className="agents-detail">
      {!agent ? <div className="agents-placeholder"><Icon name="agents" size={28} /><p>Choose an agent to see your threads.</p></div> : <>
        <header className="agents-header"><button className="btn icon ghost agents-back" aria-label={thread ? "Back to threads" : "Back to agents"} disabled={busy} onClick={() => { if (thread) setThread(null); else { setAgent(null); requestAnimationFrame(() => listTitle.current?.focus()); } }}><Icon name="back" /></button><Avatar name={agent.name} bot size={36} /><div className="grow"><h1 ref={detailTitle} tabIndex={-1}>{thread ? thread.title : agent.name}</h1><span className="hint">{agent.name} · Demo</span></div>{!thread && <button className="btn" disabled={busy} onClick={() => { returnFocus.current = document.activeElement as HTMLElement; setRemove(true); }}>Remove agent</button>}</header>
        {!thread ? <div className="agents-threads"><button className="btn primary" onClick={() => void createThread()}><Icon name="plus" size={18} /> New thread</button><h2>Threads</h2>{threads.map((t) => <button key={t.id} className="agents-thread-row" onClick={() => void openThread(t)}>{t.title}<Icon name="chevron" size={18} /></button>)}</div> : <>
          <div className="agents-messages" role="log" aria-label="Thread messages" aria-live="off">{messages.map((m) => <div key={m.id}>{m.step && <p className="hint agents-step">{m.step}</p>}{m.text && <div className={`bubble${m.role === "you" ? " mine" : ""}`}><span className="text">{m.text}</span></div>}{m.approval && <div className="agents-approval"><strong>{m.approval.title}</strong><p>{m.approval.detail}</p><div className="actions"><button className="btn primary" disabled={m.approval.answer !== undefined} onClick={() => void answer(m.approval!.id, true)}>Approve</button><button className="btn" disabled={m.approval.answer !== undefined} onClick={() => void answer(m.approval!.id, false)}>Decline</button></div>{m.approval.answer !== undefined && <p className="hint">{m.approval.answer ? "Approved" : "Declined"}</p>}</div>}</div>)}</div>
          <div className="agents-live" role="status" aria-live="polite" aria-atomic="true">{announcement}</div>
          {error && <p role="alert" className="error">{error}</p>}
          <form className="composer" onSubmit={(event) => { event.preventDefault(); void send(); }}><div className="composer-card"><textarea aria-label="Message" placeholder="Write a message" value={text} onChange={(event) => setText(event.target.value)} disabled={busy} rows={1} />{busy ? <button type="button" className="btn" onClick={() => { stop.current = true; }}>Stop</button> : <button className="btn primary" disabled={!text.trim()}>Send</button>}</div></form>
        </>}
      </>}
    </div>
    {(consent || remove) && <dialog className="sheet agents-dialog" ref={dialog} aria-labelledby="agents-dialog-title" onCancel={(event) => { event.preventDefault(); closeDialog(); }} onClose={() => closeDialog()}>
      {consent ? <><h2 id="agents-dialog-title">Use {consent.name}?</h2><p><strong>Run by:</strong> {consent.operator}</p><p><strong>Can read:</strong> {consent.access}</p><p><strong>Who sees the text:</strong> {consent.provider}</p><div className="actions"><button className="btn primary" onClick={() => { sessionConsents.current.add(consent.id); remember(consent.id); const next = consent; closeDialog(false); void selectAgent(next); }}>Allow</button><button className="btn" onClick={() => closeDialog()}>Not now</button></div></> : <><h2 id="agents-dialog-title">Remove {agent?.name}?</h2><p>This removes the agent and its demo threads.</p><div className="actions"><button className="btn danger" onClick={() => { if (agent) void api.removeAgent(agent.id).then(async () => { setAgent(null); setThread(null); closeDialog(false); await refresh(); requestAnimationFrame(() => listTitle.current?.focus()); }); }}>Remove agent</button><button className="btn" onClick={() => closeDialog()}>Cancel</button></div></>}
    </dialog>}
  </section>;
}
