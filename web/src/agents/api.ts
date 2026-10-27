export type Agent = { id: string; name: string; description: string; activity: string; operator: string; access: string; provider: string };
export type Thread = { id: string; agentId: string; title: string; updated: number };
export type Approval = { id: string; title: string; detail: string; answer?: boolean };
export type Message = { id: string; role: "you" | "agent"; text: string; step?: string; approval?: Approval };
export type StreamEvent = { type: "text"; delta: string } | { type: "step"; label: string } | ({ type: "approval" } & Approval) | { type: "done" };

export interface ScheduledTask {
  id: string;
  name: string;
  prompt: string;
  cron_expression: string;
  kind?: "cron" | "interval";
  enabled: boolean;
  status: "active" | "paused" | "completed" | "error";
  next_run_at: number | string | null;
  last_run_at?: number | string | null;
  last_status?: string | null;
  ask_before_acting?: boolean;
}

export interface ScheduledTaskCreate {
  name: string;
  prompt: string;
  cron_expression: string;
  kind?: "cron" | "interval";
  ask_before_acting?: boolean;
}

export interface ScheduleParseResult {
  name: string;
  prompt: string;
  cron_expression: string;
  summary: string;
  kind?: "cron" | "interval";
}

export interface ToolApproval {
  request_id: string;
  thread_id: string;
  run_id?: string;
  tool_name: string;
  tool_args: Record<string, unknown>;
  requested_at?: string | null;
}

export interface NotificationItem {
  id: string;
  title: string;
  body: string;
  read: boolean;
  created_at: string | number;
  thread_id?: string | null;
}

export interface AgentsApi {
  listAgents(): Promise<Agent[]>;
  listThreads(agentId: string): Promise<Thread[]>;
  newThread(agentId: string): Promise<Thread>;
  messages(threadId: string): Promise<Message[]>;
  send(threadId: string, text: string): AsyncIterable<StreamEvent>;
  answerApproval(id: string, yes: boolean): Promise<void>;
  removeAgent(id: string): Promise<void>;

  // Scheduled
  listScheduled(): Promise<ScheduledTask[]>;
  parseSchedule(text: string): Promise<ScheduleParseResult>;
  createScheduled(b: ScheduledTaskCreate): Promise<ScheduledTask>;
  runNow(id: string): Promise<void>;
  setEnabled(id: string, enabled: boolean): Promise<void>;
  removeScheduled(id: string): Promise<void>;

  // Approvals
  listApprovals(): Promise<ToolApproval[]>;

  // Notifications
  listNotifications(): Promise<NotificationItem[]>;
  markNotificationRead(id: string): Promise<void>;
}
