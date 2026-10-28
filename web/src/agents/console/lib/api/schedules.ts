import { requestJson, requestList, requestVoid } from "./_client";

export type ScheduleKind = "once" | "recurring" | "interval";

/** A run: when it was due and how it went (pending, running, succeeded, failed, skipped or missed). */
export interface Firing {
  id: string;
  due_at: number;
  /** The time zone the schedule was in when this run was due. */
  zone: string;
  status: string;
  attempt: number;
  started_at: number | null;
  finished_at: number | null;
  summary: string;
  error: string | null;
}

/** Something one chat agent does on its own at set times and reports in its chat. Times are epoch seconds. */
export interface Schedule {
  id: string;
  agent_id: string;
  agent_name: string;
  name: string;
  prompt: string;
  kind: ScheduleKind;
  cron_expression: string;
  interval_seconds: number;
  run_at: number | null;
  timezone: string;
  /** The timing in plain words. */
  timing: string;
  status: "active" | "paused" | "completed";
  quiet: boolean;
  email_results: boolean;
  next_run_at: number | null;
  last_run_at: number | null;
  recent: Firing[];
}

export interface ScheduleInput {
  agent_id: string;
  name: string;
  prompt: string;
  kind: ScheduleKind;
  cron_expression?: string;
  interval_seconds?: number;
  run_at?: number | null;
  timezone?: string;
  quiet?: boolean;
  email_results?: boolean;
}

export const schedulesApi = {
  async getSchedules(agentId?: string): Promise<Schedule[]> {
    return requestList<Schedule>(`/schedules${agentId ? `?agent_id=${encodeURIComponent(agentId)}` : ""}`);
  },
  async createSchedule(body: ScheduleInput): Promise<Schedule> {
    return requestJson<Schedule>("/schedules", { method: "POST", body: JSON.stringify(body) });
  },
  async changeSchedule(id: string, patch: { name?: string; prompt?: string; status?: "active" | "paused"; quiet?: boolean }): Promise<Schedule> {
    return requestJson<Schedule>(`/schedules/${id}`, { method: "PATCH", body: JSON.stringify(patch) });
  },
  async deleteSchedule(id: string): Promise<void> {
    await requestVoid(`/schedules/${id}`, { method: "DELETE" });
  },
  /** Runs it besides its usual times; it starts within half a minute. */
  async runScheduleNow(id: string): Promise<Firing> {
    return requestJson<Firing>(`/schedules/${id}/run`, { method: "POST" });
  },
  async getScheduleRuns(id: string): Promise<Firing[]> {
    return requestList<Firing>(`/schedules/${id}/runs`);
  },
};
