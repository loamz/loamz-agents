import type { Agent, AgentsApi, Approval, Message, StreamEvent, Thread } from "./api";

/** Everything here is a demonstration and disappears when the page is reloaded. */
export class FakeAgentsApi implements AgentsApi {
  private agents: Agent[] = [
    { id: "helper", name: "Helper", description: "Helps you think and write", activity: "Active today", operator: "Demo by Loamz", access: "Only the text you type in this demo", provider: "No provider; replies are examples" },
    { id: "organizer", name: "Organizer", description: "Helps organize your plans", activity: "Active yesterday", operator: "Demo by Loamz", access: "Only the text you type in this demo", provider: "No provider; replies are examples" },
  ];
  private threads: Thread[] = [
    { id: "h1", agentId: "helper", title: "Planning a trip", updated: 4 }, { id: "h2", agentId: "helper", title: "Writing ideas", updated: 3 },
    { id: "o1", agentId: "organizer", title: "Weekend plans", updated: 2 }, { id: "o2", agentId: "organizer", title: "Things to remember", updated: 1 },
  ];
  private conversations = new Map<string, Message[]>();
  private serial = 0;
  private clock = 4;
  private id() { return `demo-${++this.serial}`; }
  async listAgents() { return this.agents.map((a) => ({ ...a })); }
  async listThreads(agentId: string) { return this.threads.filter((t) => t.agentId === agentId).sort((a, b) => b.updated - a.updated).map((t) => ({ ...t })); }
  async newThread(agentId: string) {
    if (!this.agents.some((a) => a.id === agentId)) throw new Error("Agent not found");
    const thread = { id: this.id(), agentId, title: "New thread", updated: ++this.clock };
    this.threads.push(thread); return { ...thread };
  }
  async messages(threadId: string) { return structuredClone(this.conversations.get(threadId) ?? []); }
  async *send(threadId: string, text: string): AsyncGenerator<StreamEvent> {
    const thread = this.threads.find((t) => t.id === threadId);
    if (!thread || !text.trim()) throw new Error("Cannot send this message");
    const messages = this.conversations.get(threadId) ?? [];
    messages.push({ id: this.id(), role: "you", text });
    const reply: Message = { id: this.id(), role: "agent", text: "", step: "Reading this chat" };
    messages.push(reply); this.conversations.set(threadId, messages);
    thread.title = thread.title === "New thread" ? text.trim().slice(0, 50) : thread.title; thread.updated = ++this.clock;
    yield { type: "step", label: reply.step! };
    try {
      for (const word of "Here is an example reply to help you get started.".split(" ")) {
        await new Promise((resolve) => setTimeout(resolve, 90));
        const delta = (reply.text ? " " : "") + word; reply.text += delta;
        yield { type: "text", delta };
      }
      const approval: Approval = { id: this.id(), title: "Save this idea?", detail: "Allow this example to save the idea in this thread." };
      reply.approval = approval;
      yield { type: "approval", ...approval };
      yield { type: "done" };
    } finally { /* A stopped reply remains in memory as the text already shown. */ }
  }
  async answerApproval(id: string, yes: boolean) {
    const approval = [...this.conversations.values()].flat().find((m) => m.approval?.id === id)?.approval;
    if (!approval || approval.answer !== undefined) throw new Error("This choice has already been made.");
    approval.answer = yes;
  }
  async removeAgent(id: string) {
    this.agents = this.agents.filter((a) => a.id !== id);
    const removed = this.threads.filter((t) => t.agentId === id);
    this.threads = this.threads.filter((t) => t.agentId !== id);
    for (const thread of removed) this.conversations.delete(thread.id);
  }
}
