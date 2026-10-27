import type {
  Agent,
  AgentsApi,
  Approval,
  Message,
  NotificationItem,
  ScheduledTask,
  ScheduledTaskCreate,
  ScheduleParseResult,
  StreamEvent,
  Thread,
  ToolApproval,
} from "./api";
import { describe } from "./schedule";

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

  private scheduled: ScheduledTask[] = [
    {
      id: "demo-task-1",
      name: "Daily briefing",
      prompt: "Summarise what needs my attention today",
      cron_expression: "0 8 * * 1-5",
      kind: "cron",
      enabled: true,
      status: "active",
      next_run_at: "Tomorrow at 8:00 AM",
      ask_before_acting: true,
    },
  ];

  private approvals: ToolApproval[] = [
    {
      request_id: "demo-appr-1",
      thread_id: "h1",
      tool_name: "send_email",
      tool_args: { to: "team@example.com", subject: "Trip plans" },
      requested_at: new Date().toISOString(),
    },
  ];

  private notifications: NotificationItem[] = [
    {
      id: "demo-notif-1",
      title: "Daily briefing completed",
      body: "Generated daily report with 3 items.",
      read: false,
      created_at: new Date(Date.now() - 3600000).toISOString(),
    },
    {
      id: "demo-notif-2",
      title: "Task reminder",
      body: "Review project milestones before 5 PM.",
      read: true,
      created_at: new Date(Date.now() - 86400000).toISOString(),
    },
  ];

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
    if (approval) {
      if (approval.answer !== undefined) throw new Error("This choice has already been made.");
      approval.answer = yes;
    }
    // Also update approvals list
    this.approvals = this.approvals.filter((a) => a.request_id !== id);
  }
  async removeAgent(id: string) {
    this.agents = this.agents.filter((a) => a.id !== id);
    const removed = this.threads.filter((t) => t.agentId === id);
    this.threads = this.threads.filter((t) => t.agentId !== id);
    for (const thread of removed) this.conversations.delete(thread.id);
  }

  // Scheduled
  async listScheduled(): Promise<ScheduledTask[]> {
    return structuredClone(this.scheduled);
  }

  async parseSchedule(text: string): Promise<ScheduleParseResult> {
    const lower = text.toLowerCase();
    let cron = "0 8 * * *";
    let kind: "cron" | "interval" = "cron";
    if (lower.includes("weekday")) cron = "0 8 * * 1-5";
    else if (lower.includes("hourly") || lower.includes("hour")) cron = "0 * * * *";
    else if (lower.includes("week") || lower.includes("friday")) cron = "0 9 * * 5";
    else if (lower.includes("minute")) cron = "* * * * *";

    const summary = describe({ kind, expression: cron });
    return {
      name: text.slice(0, 30).trim() || "Scheduled task",
      prompt: text,
      cron_expression: cron,
      kind,
      summary,
    };
  }

  async createScheduled(b: ScheduledTaskCreate): Promise<ScheduledTask> {
    const task: ScheduledTask = {
      id: this.id(),
      name: b.name,
      prompt: b.prompt,
      cron_expression: b.cron_expression,
      kind: b.kind ?? "cron",
      enabled: true,
      status: "active",
      next_run_at: "Tomorrow at 8:00 AM",
      ask_before_acting: b.ask_before_acting ?? true,
    };
    this.scheduled.push(task);
    return structuredClone(task);
  }

  async runNow(id: string): Promise<void> {
    const task = this.scheduled.find((t) => t.id === id);
    if (!task) throw new Error("Task not found");
  }

  async setEnabled(id: string, enabled: boolean): Promise<void> {
    const task = this.scheduled.find((t) => t.id === id);
    if (!task) throw new Error("Task not found");
    task.enabled = enabled;
    task.status = enabled ? "active" : "paused";
  }

  async removeScheduled(id: string): Promise<void> {
    this.scheduled = this.scheduled.filter((t) => t.id !== id);
  }

  // Approvals
  async listApprovals(): Promise<ToolApproval[]> {
    return structuredClone(this.approvals);
  }

  // Notifications
  async listNotifications(): Promise<NotificationItem[]> {
    return structuredClone(this.notifications);
  }

  async markNotificationRead(id: string): Promise<void> {
    const item = this.notifications.find((n) => n.id === id);
    if (item) item.read = true;
  }
}
