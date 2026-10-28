"use client";

import { useCallback, useEffect, useState } from "react";
import { CalendarClock, Pause, Play, Plus, Trash2, Zap } from "lucide-react";
import { Button, Checkbox, Dialog, DialogContent, Input, Segmented, Select, Textarea, confirmAction, toast } from "../../../../design";
import { api } from "../../lib/api";
import type { Firing, Schedule } from "../../lib/api/schedules";
import { reportError } from "../../lib/report-error";

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const FREQUENCY = [
  { value: "daily", label: "Every day" },
  { value: "weekdays", label: "Every weekday" },
  { value: "weekly", label: "Every week" },
  { value: "monthly", label: "Every month" },
  { value: "hours", label: "Every few hours" },
];
const zoneOfThisDevice = () => { try { return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"; } catch { return "UTC"; } };
/** A moment as the clock read in the schedule's own zone (the zone it was set for), with the zone's short name. */
const when = (epoch: number | null, zone: string) => {
  if (!epoch) return "none";
  const at = new Date(epoch * 1000);
  const opts: Intl.DateTimeFormatOptions = { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", timeZoneName: "short" };
  try { return at.toLocaleString([], { ...opts, timeZone: zone }); } catch { return at.toLocaleString([], { ...opts, timeZone: "UTC" }); }
};
const BADGE: Record<string, string> = { succeeded: "text-success", failed: "text-danger", skipped: "text-muted", missed: "text-danger", running: "text-accent", pending: "text-muted" };

/**
 * A chat agent's schedules: what it does on its own at set times, reporting in its chat. With `agentId` it is that agent's, with an add form;
 * without, it is all of the person's, each marked with its agent (the overview in Settings).
 */
export function ScheduleList({ agentId, agentName }: { agentId?: string; agentName?: string }) {
  const [items, setItems] = useState<Schedule[] | null>(null);
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const load = useCallback(() => api.getSchedules(agentId).then(setItems, (err) => reportError("Couldn't load the schedules", err)), [agentId]);
  useEffect(() => { void load(); const id = setInterval(() => void load(), 20_000); return () => clearInterval(id); }, [load]);

  const act = async (work: () => Promise<unknown>, failure: string, done?: string) => {
    try { await work(); if (done) toast.success(done); await load(); } catch (err) { reportError(failure, err); }
  };
  const remove = async (s: Schedule) => {
    if (await confirmAction({ title: `Delete “${s.name}”?`, description: "It stops, and its history goes with it.", confirmLabel: "Delete", danger: true })) await act(() => api.deleteSchedule(s.id), "Couldn't delete it");
  };

  return (
    <div className="space-y-3">
      {items === null && <p className="text-sm text-muted" aria-busy>Loading…</p>}
      {items?.length === 0 && <p className="text-sm text-muted">{agentId ? `${agentName ?? "This agent"} has nothing scheduled.` : "Nothing is scheduled. Open one of your agents to add something, or ask it to."}</p>}
      <ul className="space-y-2">
        {items?.map((s) => (
          <li key={s.id} className="rounded-xl bg-background p-3">
            <div className="flex items-start gap-3">
              <CalendarClock className="icon-free mt-0.5 size-4 shrink-0 text-muted" aria-hidden />
              <button type="button" className="min-w-0 flex-1 cursor-pointer text-left" aria-expanded={open === s.id} onClick={() => setOpen(open === s.id ? null : s.id)}>
                <span className="block truncate text-sm font-medium text-foreground">{s.name}{!agentId && <span className="font-normal text-muted"> · {s.agent_name}</span>}</span>
                <span className="block text-xs text-muted">{s.timing}{s.quiet ? ", only when there is something to report" : ""}</span>
                <span className="block text-xs text-muted">{s.status === "paused" ? "Paused" : s.status === "completed" ? "Done" : `Next: ${when(s.next_run_at, s.timezone)}`}{s.last_run_at ? ` · Last: ${when(s.last_run_at, s.timezone)}` : ""}</span>
              </button>
              <span className="flex shrink-0 gap-0.5">
                <Button variant="ghost" size="icon" className="size-8" aria-label={`Run ${s.name} now`} title="Run now" onClick={() => void act(() => api.runScheduleNow(s.id), "Couldn't start it", "Starting within half a minute")}><Zap className="icon-free size-4" /></Button>
                {s.status !== "completed" && <Button variant="ghost" size="icon" className="size-8" aria-label={s.status === "paused" ? `Resume ${s.name}` : `Pause ${s.name}`} onClick={() => void act(() => api.changeSchedule(s.id, { status: s.status === "paused" ? "active" : "paused" }), "Couldn't change it")}>{s.status === "paused" ? <Play className="icon-free size-4" /> : <Pause className="icon-free size-4" />}</Button>}
                <Button variant="ghost" size="icon" className="size-8 text-danger" aria-label={`Delete ${s.name}`} onClick={() => void remove(s)}><Trash2 className="icon-free size-4" /></Button>
              </span>
            </div>
            {open === s.id && <Runs schedule={s} />}
          </li>
        ))}
      </ul>
      {agentId && <Button variant="ghost" size="sm" className="-ml-1 text-accent" onClick={() => setAdding(true)}><Plus className="icon-free size-4" /> Add a schedule</Button>}
      {adding && agentId && <AddSchedule agentId={agentId} onClose={() => setAdding(false)} onMade={() => { setAdding(false); void load(); }} />}
    </div>
  );
}

function Runs({ schedule }: { schedule: Schedule }) {
  const [runs, setRuns] = useState<Firing[] | null>(null);
  useEffect(() => { void api.getScheduleRuns(schedule.id).then(setRuns, () => setRuns([])); }, [schedule.id, schedule.last_run_at]);
  return (
    <div className="mt-3 border-t border-border pt-3 text-xs">
      <p className="mb-2 text-muted">What it does: {schedule.prompt}</p>
      {runs === null ? <p className="text-muted">Loading…</p> : runs.length === 0 ? <p className="text-muted">It has not run yet.</p> : (
        <ul className="space-y-1.5">
          {runs.map((r) => (
            <li key={r.id}>
              <span className={BADGE[r.status] ?? "text-muted"}>{r.status}</span> · {when(r.due_at, r.zone)}{r.attempt > 1 ? ` · attempt ${r.attempt}` : ""}
              {(r.summary || r.error) && <span className="block text-muted">{(r.error ?? r.summary).slice(0, 240)}</span>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function AddSchedule({ agentId, onClose, onMade }: { agentId: string; onClose: () => void; onMade: () => void }) {
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [mode, setMode] = useState<"repeat" | "once">("repeat");
  const [frequency, setFrequency] = useState("weekdays");
  const [time, setTime] = useState("08:00");
  const [day, setDay] = useState("1");
  const [dayOfMonth, setDayOfMonth] = useState("1");
  const [hours, setHours] = useState("4");
  const [at, setAt] = useState("");
  const [zone, setZone] = useState(zoneOfThisDevice());
  const [quiet, setQuiet] = useState(false);
  const [email, setEmail] = useState(false);
  const [busy, setBusy] = useState(false);

  const create = async () => {
    const [h, m] = time.split(":").map((n) => Number(n) || 0);
    let body: Parameters<typeof api.createSchedule>[0] = { agent_id: agentId, name: name.trim(), prompt: prompt.trim(), kind: "recurring", timezone: zone.trim(), quiet, email_results: email };
    if (mode === "once") {
      if (!at) return toast.error("Pick the day and time.");
      // The picked time is the wall clock in the chosen zone, whatever this device's clock says.
      const guess = new Date(at);
      const wall = new Date(guess.toLocaleString("en-US", { timeZone: zone.trim() || "UTC" }));
      body = { ...body, kind: "once", run_at: (guess.getTime() + (guess.getTime() - wall.getTime())) / 1000 };
    } else if (frequency === "hours") body = { ...body, kind: "interval", interval_seconds: Math.max(1, Number(hours) || 1) * 3600 };
    else body = { ...body, cron_expression: frequency === "daily" ? `${m} ${h} * * *` : frequency === "weekdays" ? `${m} ${h} * * 1-5` : frequency === "weekly" ? `${m} ${h} * * ${day}` : `${m} ${h} ${Math.min(28, Math.max(1, Number(dayOfMonth) || 1))} * *` };
    setBusy(true);
    try { await api.createSchedule(body); toast.success("Scheduled"); onMade(); } catch (err) { reportError("Couldn't schedule it", err); } finally { setBusy(false); }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Add a schedule">
        <div className="space-y-3">
          <Input aria-label="Name" placeholder="Morning brief" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} autoFocus />
          <Textarea aria-label="What to do" rows={3} maxLength={2000} placeholder="Go through my inbox and tell me what needs a reply today." value={prompt} onChange={(e) => setPrompt(e.target.value)} />
          <Segmented label="How often" value={mode} onChange={setMode} options={[{ value: "repeat", label: "Repeats" }, { value: "once", label: "Once" }]} />
          {mode === "once" ? (
            <Input type="datetime-local" aria-label="Day and time" value={at} onChange={(e) => setAt(e.target.value)} />
          ) : (
            <div className="flex flex-wrap items-center gap-2">
              <Select aria-label="Frequency" className="w-44" value={frequency} onValueChange={setFrequency} options={FREQUENCY} />
              {frequency === "weekly" && <Select aria-label="Day" className="w-36" value={day} onValueChange={setDay} options={DAYS.map((d, i) => ({ value: String(i), label: d }))} />}
              {frequency === "monthly" && <Input aria-label="Day of the month" className="w-20" type="number" min={1} max={28} value={dayOfMonth} onChange={(e) => setDayOfMonth(e.target.value)} />}
              {frequency === "hours" ? <><Input aria-label="Hours" className="w-20" type="number" min={1} max={168} value={hours} onChange={(e) => setHours(e.target.value)} /><span className="text-sm text-muted">hours</span></> : <Input aria-label="Time" className="w-28" type="time" value={time} onChange={(e) => setTime(e.target.value)} />}
            </div>
          )}
          <label className="block space-y-1 text-xs text-muted">Time zone<Input aria-label="Time zone" value={zone} onChange={(e) => setZone(e.target.value)} /></label>
          <Checkbox checked={quiet} onChange={(e) => setQuiet(e.target.checked)} label="Only tell me when there is something to report" />
          <Checkbox checked={email} onChange={(e) => setEmail(e.target.checked)} label="Also email me the result" />
          <p className="text-xs text-muted">It runs on its own and reports in this agent's chat. Anything that sends, books or deletes asks you first.</p>
          <div className="flex justify-end gap-2">
            <Button onClick={onClose}>Cancel</Button>
            <Button variant="primary" disabled={busy || !name.trim() || !prompt.trim()} onClick={() => void create()}>{busy ? "Adding…" : "Add"}</Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
