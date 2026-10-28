"use client";

import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowUp, Loader2 } from "lucide-react";
import { Logo } from "../../../marketplace/Logo";
import type { Listing } from "../../../marketplace/api";
import { Button, Textarea, toast } from "../../../../design";
import { setAddress } from "../../../../shell/history";
import { api } from "../../lib/api";
import type { Agent, AgentDraft, ToolInfo } from "../../lib/api/agents";
import { reportError } from "../../lib/report-error";
import { AbilitiesField, AdvancedField, BLANK, DRAFT, FormPage, IdentityFields, InstructionsField, useAgentForm } from "./agentForm";
import { focusOnOpen } from "../../../../flags";

/** What came with the form when it went to a vendor's sign-in: the sentence it was written from, and what its example works best with. */
type Extra = { idea?: string; drafted?: AgentDraft | null; wants?: string[] };
const kept = (): Extra => {
  try { return JSON.parse(sessionStorage.getItem(`${DRAFT}.extra`) ?? "{}") as Extra; } catch { return {}; }
};
// The written-out agent has its own address, so a reload (which goes through sign-in and back) opens it again.
const building = () => new URLSearchParams(window.location.search).get("step") === "build";

/**
 * Making an agent the way a person would ask for one, as in Claude's and OpenAI's consoles: first one question ("what should it do?") with
 * examples under it, then the agent written out to read and change, with what it still needs beside it, and Create.
 */
export function NewAgent({ tools, onBack, onCreated }: { tools: ToolInfo[]; onBack: () => void; onCreated: (agent: Agent) => void }) {
  // Back from a vendor's sign-in, or reloaded while reading it, the form is open again as it was.
  const returning = useRef(building() || (() => { try { return sessionStorage.getItem("agent.back") !== null; } catch { return false; } })());
  const form = useAgentForm(null, returning.current);
  const { value, setValue, catalog } = form;
  const back = useRef(returning.current ? kept() : {});
  const [stage, setStage] = useState<"start" | "build">(() => (returning.current ? "build" : "start"));
  const [idea, setIdea] = useState(back.current.idea ?? "");
  const [drafting, setDrafting] = useState(false);
  const [drafted, setDrafted] = useState<AgentDraft | null>(back.current.drafted ?? null);
  // What a chosen example works best with (email, calendar, ...): shown with every app that gives it.
  const [wants, setWants] = useState<string[]>(back.current.wants ?? []);
  // Kept as they change, so a reload or a Connect anywhere on the page comes back to all of it.
  useEffect(() => { try { sessionStorage.setItem(`${DRAFT}.extra`, JSON.stringify({ idea, drafted, wants })); } catch { /* not kept */ } }, [idea, drafted, wants]);
  useEffect(() => { if (stage === "build") try { sessionStorage.setItem(DRAFT, JSON.stringify(value)); } catch { /* not kept */ } }, [stage, value]);

  // The written-out agent is a step of its own in the history, so Back (and the phone's back gesture) returns to the question.
  useEffect(() => {
    const pop = () => setStage(building() ? "build" : "start");
    window.addEventListener("popstate", pop);
    return () => window.removeEventListener("popstate", pop);
  }, []);
  const toBuild = () => {
    if (!building()) setAddress("push", window.history.state, `${window.location.pathname}?step=build`);
    setStage("build");
  };
  const toStart = () => (building() ? window.history.back() : setStage("start"));

  const draft = async () => {
    if (idea.trim().length < 3 || drafting) return;
    setDrafting(true);
    try {
      const made = await api.draftAgent(idea.trim());
      setValue({ ...BLANK, name: made.name, role: made.role, instructions: made.instructions, abilities: made.abilities });
      setWants([]);
      setDrafted(made);
      toBuild();
    } catch (err) {
      reportError("Couldn't write that agent", err);
    } finally {
      setDrafting(false);
    }
  };
  const fromExample = (t: Listing) => {
    setValue({ ...BLANK, name: t.agentName ?? t.name, role: t.role ?? "", instructions: t.instructions ?? "", abilities: t.includes ?? [] });
    setWants(t.wants ?? []);
    setDrafted(null);
    toBuild();
  };
  const fromScratch = () => {
    setValue(BLANK);
    setWants([]);
    setDrafted(null);
    toBuild();
  };
  const create = async () => {
    const saved = await form.save();
    if (!saved) return;
    try { sessionStorage.removeItem(`${DRAFT}.extra`); } catch { /* nothing kept */ }
    toast.success(`${saved.name} is ready. Say hello.`);
    onCreated(saved);
  };
  const cancel = () => {
    try { sessionStorage.removeItem(DRAFT); sessionStorage.removeItem(`${DRAFT}.extra`); } catch { /* nothing kept */ }
    onBack();
  };

  const examples = catalog.filter((i) => i.kind === "Agent");
  const byId = new Map(catalog.map((i) => [i.id, i]));

  if (stage === "start") {
    return (
      <div className="scroll-area @container h-full min-h-0 w-full bg-background text-foreground">
        <div className="mx-auto flex min-h-full w-full max-w-5xl flex-col px-4 pb-12 pt-[var(--menu-room,3.5rem)] sm:px-8 sm:pt-6">
          <Button variant="ghost" size="icon" aria-label="Back" onClick={cancel} className="-ml-2 self-start"><ArrowLeft /></Button>
          <div className="mx-auto mt-6 w-full max-w-3xl text-center @3xl:mt-14">
            <h1 className="text-2xl font-semibold tracking-tight text-foreground @3xl:text-3xl">What should your agent do?</h1>
            <p className="mt-2 text-sm text-muted">Say it the way you would ask a colleague. You can change everything before it is created.</p>
            <form
              className="mt-6 rounded-2xl border border-border bg-card text-left shadow-sm transition-colors focus-within:border-border-hover"
              onSubmit={(e) => { e.preventDefault(); void draft(); }}
            >
              <Textarea
                autoFocus={focusOnOpen()}
                className="min-h-28 resize-none border-0 bg-transparent px-4 pb-1 pt-4 text-base font-normal"
                rows={3}
                maxLength={1000}
                value={idea}
                aria-label="What should your agent do?"
                placeholder="e.g. Each morning, go through my inbox, tell me what needs a reply today, and draft the replies for the urgent ones."
                onChange={(e) => setIdea(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void draft(); } }}
                disabled={drafting}
              />
              <div className="flex items-center justify-between gap-3 px-3 pb-3">
                <span role="status" className="text-xs text-muted">{drafting ? "Writing your agent. This takes a few seconds." : "Enter to send, Shift + Enter for a new line"}</span>
                <Button type="submit" variant="primary" size="icon" className="rounded-full" aria-label="Write my agent" disabled={idea.trim().length < 3 || drafting}>
                  {drafting ? <Loader2 className="animate-spin" /> : <ArrowUp />}
                </Button>
              </div>
            </form>
          </div>

          <div className="mt-12 flex items-baseline justify-between gap-3">
            <h2 className="text-sm font-semibold text-foreground">Or start from an example</h2>
            <Button variant="ghost" size="sm" className="text-accent" onClick={fromScratch}>Start from scratch</Button>
          </div>
          <ul className="mt-3 grid gap-3 @2xl:grid-cols-2 @5xl:grid-cols-3">
            {examples.map((t) => {
              const uses = (t.includes ?? []).map((id) => byId.get(id)).filter((c): c is Listing => !!c);
              return (
                <li key={t.id}>
                  <button type="button" onClick={() => fromExample(t)} className="flex h-full w-full cursor-pointer flex-col items-start gap-1.5 rounded-xl bg-card p-4 text-left transition-colors hover:bg-card-hover">
                    <span className="text-sm font-medium text-foreground">{t.name}</span>
                    <span className="line-clamp-2 text-xs leading-relaxed text-muted">{t.role}</span>
                    {uses.length > 0 && (
                      <span className="mt-auto flex items-center gap-1.5 pt-2" aria-label={`Uses ${uses.map((c) => c.name).join(", ")}`}>
                        {uses.slice(0, 6).map((c) => <span key={c.id} title={c.name}><Logo item={c} size={20} /></span>)}
                      </span>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      </div>
    );
  }

  const chosenApps = value.abilities.map((id) => byId.get(id)).filter((c): c is Listing => !!c && c.kind === "Connector");
  // What the example works best with (email, calendar, ...) that the agent does not have yet: one row each, with what could give it.
  const unmet = wants.filter((w) => !chosenApps.some((c) => c.provides?.includes(w)));

  return (
    <FormPage
      title={value.name.trim() || "New agent"}
      subtitle={drafted ? "Written from what you asked. Read it, change what you like, then create it." : "Read it, change what you like, then create it."}
      onBack={toStart}
      actions={<Button variant="primary" disabled={!form.ready || form.busy} onClick={() => void create()}>{form.busy ? "Creating…" : "Create agent"}</Button>}
    >
      <div className="mx-auto w-full max-w-3xl space-y-6">
        {drafted && idea.trim() && (
          <p className="text-sm text-muted">
            You asked for: <span className="text-foreground">{idea.trim()}</span>{" "}
            <Button variant="ghost" size="sm" className="-my-1 text-accent" onClick={toStart}>Ask differently</Button>
          </p>
        )}
        {(unmet.length > 0 || (drafted?.missing ?? []).length > 0) && (
          <div className="space-y-2 rounded-2xl bg-card p-4 text-sm">
            {unmet.map((w) => {
              const ways = catalog.filter((c) => c.kind === "Connector" && c.provides?.includes(w));
              return (
                <div key={w} className="flex flex-wrap items-center gap-2">
                  <span className="text-foreground">Works best with {w}:</span>
                  {ways.length === 0 ? <span className="text-xs text-muted">nothing offers this yet.</span> : ways.map((c) => c.configured ? (
                    <Button key={c.id} size="sm" variant="secondary" onClick={() => setValue({ ...value, abilities: [...value.abilities, c.id] })}><Logo item={c} size={16} /> {c.name}</Button>
                  ) : (
                    <span key={c.id} className="inline-flex h-8 items-center gap-1.5 px-1 text-xs text-muted"><Logo item={c} size={16} /> {c.name}, coming soon</span>
                  ))}
                </div>
              );
            })}
            {(drafted?.missing ?? []).map((m) => <p key={m} className="text-xs text-muted">It would also like {m}, which can't be connected yet.</p>)}
          </div>
        )}
        <IdentityFields form={form} />
        <InstructionsField form={form} />
        <AbilitiesField form={form} tools={tools} />
        <AdvancedField form={form} />
      </div>
    </FormPage>
  );
}
