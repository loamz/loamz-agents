import { authed, ApiError } from "../api";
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

/** The Loamz Agents server, reached through this site's own address (`/agents-api`) with the signed-in person's token.
 * One assistant for now: threads belong to the person, and the server picks the model. */
const BASE = "/agents-api/api/v1";

const ASSISTANT: Agent = {
  id: "assistant", name: "Assistant", description: "Your Loamz assistant", activity: "",
  operator: "Loamz", access: "The text you send in these conversations",
  provider: "OpenAI, the model provider, receives the text you send",
};

async function check(r: Response): Promise<Response> {
  if (r.ok) return r;
  let title = "Something went wrong", detail = "Try again.";
  try { const b = (await r.json()) as { title?: string; detail?: string }; title = b.title ?? title; detail = b.detail ?? detail; } catch { /* keep the defaults */ }
  throw new ApiError(r.status, title, detail);
}

type Wire = { type?: string; text?: string; content?: string; error?: string; request_id?: string; tool_name?: string; tool_args?: unknown; summary?: string };

/** Reads server-sent events: blocks of `data: {json}` lines, ended by `[DONE]`. */
export async function* events(r: Response): AsyncGenerator<Wire> {
  const reader = r.body?.getReader();
  if (!reader) return;
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let end: number;
    while ((end = buffer.indexOf("\n\n")) >= 0) {
      const block = buffer.slice(0, end); buffer = buffer.slice(end + 2);
      for (const line of block.split("\n")) {
        if (!line.startsWith("data:")) continue;
        const data = line.slice(5).trim();
        if (data === "[DONE]") return;
        try { yield JSON.parse(data) as Wire; } catch { /* a partial or odd line is skipped */ }
      }
    }
  }
}

export class RealAgentsApi implements AgentsApi {
  async listAgents() { return [ASSISTANT]; }

  async listThreads(_agentId: string): Promise<Thread[]> {
    const r = await check(await authed(`${BASE}/threads?page_size=50`));
    const body = (await r.json()) as { items: { id: string; name: string | null; updated_at: string }[] };
    body.items.forEach((t) => { if (t.name && t.name !== "New chat") this.named.add(t.id); });
    return body.items.map((t) => ({ id: t.id, agentId: ASSISTANT.id, title: t.name || "New chat", updated: Date.parse(t.updated_at) || 0 }));
  }

  async newThread(agentId: string): Promise<Thread> {
    const r = await check(await authed(`${BASE}/threads`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ name: "New chat" }) }));
    const t = (await r.json()) as { id: string; name: string | null };
    return { id: t.id, agentId, title: t.name || "New chat", updated: Date.now() };
  }

  async messages(threadId: string): Promise<Message[]> {
    const r = await check(await authed(`${BASE}/threads/${threadId}/messages`));
    const body = (await r.json()) as { items: Wire[] };
    const out: Message[] = [];
    let reply: Message | null = null; // the assistant's text of the turn being read, built from its deltas
    body.items.forEach((e, i) => {
      const text = e.text ?? e.content ?? "";
      if (e.type === "user.message" && text) { reply = null; out.push({ id: `u${i}`, role: "you", text }); }
      else if (e.type === "text.delta") {
        if (!reply) { reply = { id: `a${i}`, role: "agent", text: "" }; out.push(reply); }
        reply.text += text;
      } else if (e.type === "turn.completed" && text) {
        if (reply) reply.text = text; else out.push({ id: `a${i}`, role: "agent", text });
        reply = null;
      }
    });
    return out;
  }

  private named = new Set<string>();

  async *send(threadId: string, text: string): AsyncGenerator<StreamEvent> {
    // A conversation is named by how it began, so Recents says what each one is about.
    if (!this.named.has(threadId)) {
      this.named.add(threadId);
      void authed(`${BASE}/threads/${threadId}`, { method: "PATCH", headers: { "content-type": "application/json" }, body: JSON.stringify({ name: text.trim().replace(/\s+/g, " ").slice(0, 50) }) }).catch(() => undefined);
    }
    const r = await check(await authed(`${BASE}/chat`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ thread_id: threadId, prompt: text }) }));
    for await (const e of events(r)) {
      if (e.type === "text.delta" && e.text) yield { type: "text", delta: e.text };
      else if (e.type === "tool.call") yield { type: "step", label: `Using ${(e.tool_name ?? "a tool").replaceAll("_", " ")}` };
      else if (e.type === "approval.requested" && e.request_id) {
        const approval: Approval = { id: e.request_id, title: `Allow ${(e.tool_name ?? "this action").replaceAll("_", " ")}?`, detail: e.summary ?? "The assistant wants your approval to continue." };
        yield { type: "approval", ...approval };
      } else if (e.type === "run.failed") throw new ApiError(502, "The assistant could not answer", e.error ?? "Try again in a moment.");
      else if (e.type === "run.completed" || e.type === "run.cancelled") break;
    }
    yield { type: "done" };
  }

  async answerApproval(id: string, yes: boolean) {
    await check(await authed(`${BASE}/chat/respond/${id}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ action: yes ? "approve" : "deny" }) }));
  }

  async removeAgent() { /* the assistant is part of the app */ }

  // Scheduled
  async listScheduled(): Promise<ScheduledTask[]> {
    const r = await check(await authed(`${BASE}/scheduled`));
    const items = (await r.json()) as Array<{
      id: string;
      name: string;
      prompt: string;
      cron_expression: string;
      kind?: "cron" | "interval";
      status: "active" | "paused" | "completed" | "error";
      next_run_at: number | string | null;
      last_run_at?: number | string | null;
      recent_runs?: Array<{ status: string }>;
      ask_before_acting?: boolean;
    }>;
    return items.map((t) => ({
      id: t.id,
      name: t.name,
      prompt: t.prompt,
      cron_expression: t.cron_expression,
      kind: t.kind,
      enabled: t.status === "active",
      status: t.status,
      next_run_at: t.next_run_at,
      last_run_at: t.last_run_at,
      last_status: t.recent_runs?.[0]?.status ?? null,
      ask_before_acting: t.ask_before_acting,
    }));
  }

  async parseSchedule(text: string): Promise<ScheduleParseResult> {
    const r = await check(
      await authed(`${BASE}/scheduled/parse`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ text }),
      })
    );
    const body = (await r.json()) as {
      name: string;
      prompt: string;
      cron_expression: string;
      kind: "cron" | "interval";
    };
    const summary = describe({ kind: body.kind, expression: body.cron_expression });
    return {
      name: body.name,
      prompt: body.prompt,
      cron_expression: body.cron_expression,
      kind: body.kind,
      summary,
    };
  }

  async createScheduled(b: ScheduledTaskCreate): Promise<ScheduledTask> {
    const r = await check(
      await authed(`${BASE}/scheduled`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          name: b.name,
          prompt: b.prompt,
          cron_expression: b.cron_expression,
          kind: b.kind ?? "cron",
          ask_before_acting: b.ask_before_acting ?? true,
        }),
      })
    );
    const t = (await r.json()) as {
      id: string;
      name: string;
      prompt: string;
      cron_expression: string;
      kind?: "cron" | "interval";
      status: "active" | "paused" | "completed" | "error";
      next_run_at: number | string | null;
      ask_before_acting?: boolean;
    };
    return {
      id: t.id,
      name: t.name,
      prompt: t.prompt,
      cron_expression: t.cron_expression,
      kind: t.kind,
      enabled: t.status === "active",
      status: t.status,
      next_run_at: t.next_run_at,
      ask_before_acting: t.ask_before_acting,
    };
  }

  async runNow(id: string): Promise<void> {
    await check(await authed(`${BASE}/scheduled/${id}/run`, { method: "POST" }));
  }

  async setEnabled(id: string, enabled: boolean): Promise<void> {
    await check(
      await authed(`${BASE}/scheduled/${id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ status: enabled ? "active" : "paused" }),
      })
    );
  }

  async removeScheduled(id: string): Promise<void> {
    await check(await authed(`${BASE}/scheduled/${id}`, { method: "DELETE" }));
  }

  // Approvals
  async listApprovals(): Promise<ToolApproval[]> {
    try {
      const r = await check(await authed(`${BASE}/approvals`));
      return (await r.json()) as ToolApproval[];
    } catch {
      return [];
    }
  }

  // Notifications
  async listNotifications(): Promise<NotificationItem[]> {
    try {
      const r = await check(await authed(`${BASE}/notifications`));
      const data = (await r.json()) as {
        items: Array<{
          id: string;
          title: string;
          body: string;
          created_at: string | number;
          read_at: string | number | null;
          thread_id?: string | null;
        }>;
      };
      return data.items.map((n) => ({
        id: n.id,
        title: n.title,
        body: n.body,
        read: Boolean(n.read_at),
        created_at: n.created_at,
        thread_id: n.thread_id,
      }));
    } catch {
      return [];
    }
  }

  async markNotificationRead(id: string): Promise<void> {
    await check(await authed(`${BASE}/notifications/${id}/read`, { method: "POST" }));
  }
}
