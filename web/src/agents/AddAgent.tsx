import { useState } from "react";
import { ApiError, json } from "../api";
import type { Engine } from "../engine";
import { Button, Dialog, DialogContent, DialogFooter } from "../design";
import { AGENTS, type DirectoryAgent } from "./directory";

/** Consent is required for both a new private chat and adding an agent to a named group. */
export function AddAgent({ engine, conversation, onClose, onStarted, onCreate }: { engine: Engine; conversation?: string; onClose: () => void; onStarted?: (id: string) => void; /** Offers "Make your own agent": it hands over to the agent form. */ onCreate?: () => void }) {
  const [agent, setAgent] = useState<DirectoryAgent | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const add = async () => {
    if (!agent || busy) return;
    setBusy(true); setError("");
    try {
      const email = agent.email.trim().toLowerCase();
      const { contacts } = await json<{ contacts: { email: string; account: string }[] }>("POST", "/api/v1/contacts/lookup", { emails: [email] });
      const target = contacts.find((contact) => contact.email.toLowerCase() === email);
      if (!target) throw new Error("We could not find that agent. Please try again later.");
      if (conversation) {
        const action = engine.groupActions(conversation);
        if (!action.named || !action.manage) throw new Error("Only a group admin can add an agent.");
        const previous = new Set(engine.chats().find((chat) => chat.id === conversation)?.agents.map((member) => member.account) ?? []);
        await engine.addGroupMember(conversation, agent.email);
        const current = engine.chats().find((chat) => chat.id === conversation);
        if (previous.has(target.account) || !current?.agents.some((member) => member.account === target.account)) throw new Error("We could not confirm that the agent joined. Check the group members and try again.");
        onClose();
      } else {
        const id = await engine.startChat(agent.email);
        const current = engine.chats().find((chat) => chat.id === id);
        if (!current?.isBotChat || !current.agents.some((member) => member.account === target.account)) throw new Error("We could not confirm the agent's identity. Check the chat before sending a message.");
        onClose(); onStarted?.(id);
      }
    } catch (err) { setError(err instanceof ApiError || err instanceof Error ? err.message : "That did not work. Check your connection and try again."); }
    finally { setBusy(false); }
  };
  return <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <DialogContent title={agent ? `Add ${agent.name} to ${conversation ? "this chat" : "a chat"}?` : "Add an agent"} onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }} onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}>
      {!agent ? <><ul className="agent-picker">{AGENTS.map((item) => <li key={item.handle}><div><strong>{item.name}</strong><p className="hint">{item.description}</p></div><Button onClick={() => setAgent(item)}>Choose {item.name}</Button></li>)}</ul>{onCreate && <Button variant="primary" onClick={onCreate}>Make your own agent</Button>}</> : <div className="space-y-3 text-sm">
        <p>Loamz runs {agent.name}. It can read new messages here, but not earlier messages. OpenAI receives the text sent to {agent.name}.</p>
        <p>{conversation ? `Everyone here will see ${agent.name} in the member list. An admin can remove it from Group info.` : `You can delete the chat to remove ${agent.name}.`}</p>
        {error && <p className="text-danger" role="alert">{error}</p>}
        <DialogFooter><Button disabled={busy} onClick={() => setAgent(null)}>Back</Button><Button variant="primary" disabled={busy} onClick={() => void add()}>{busy ? "Adding…" : `Add ${agent.name}`}</Button></DialogFooter>
      </div>}
    </DialogContent>
  </Dialog>;
}
