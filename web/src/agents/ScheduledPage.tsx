import { CalendarClock, Check, MoreVertical, Play, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  Page,
  PageEmpty,
  SettingGroup,
  SettingRow,
  Textarea,
} from "../design";
import { Switch } from "../me/Switch";
import type { AgentsApi, ScheduledTask } from "./api";
import { describe } from "./schedule";

function formatNextRun(val: number | string | null | undefined): string {
  if (!val) return "Not scheduled";
  if (typeof val === "number") {
    // If unix seconds (less than 1e11), convert to ms
    const ms = val < 1e11 ? val * 1000 : val;
    const d = new Date(ms);
    return d.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  }
  const d = new Date(val);
  if (!isNaN(d.getTime())) {
    return d.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  }
  return String(val);
}

export function ScheduledPage({ api }: { api: AgentsApi }) {
  const [tasks, setTasks] = useState<ScheduledTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  // Dialog state
  const [openNew, setOpenNew] = useState(false);
  const [promptInput, setPromptInput] = useState("");
  const [nameInput, setNameInput] = useState("");
  const [cronInput, setCronInput] = useState("0 8 * * 1-5");
  const [summaryLine, setSummaryLine] = useState("");
  const [askBeforeActing, setAskBeforeActing] = useState(true);
  const [parsing, setParsing] = useState(false);
  const [saving, setSaving] = useState(false);

  const load = async () => {
    try {
      setError("");
      const list = await api.listScheduled();
      setTasks(list);
    } catch {
      setError("Could not load scheduled tasks.");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleBlurParse = async () => {
    const text = promptInput.trim();
    if (!text) return;
    setParsing(true);
    try {
      const res = await api.parseSchedule(text);
      if (res.summary) setSummaryLine(res.summary);
      if (res.name && !nameInput) setNameInput(res.name);
      if (res.cron_expression) setCronInput(res.cron_expression);
    } catch {
      // Keep existing
    } finally {
      setParsing(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!promptInput.trim() || saving) return;
    setSaving(true);
    setError("");
    try {
      const name = nameInput.trim() || promptInput.slice(0, 30).trim() || "Scheduled task";
      await api.createScheduled({
        name,
        prompt: promptInput.trim(),
        cron_expression: cronInput,
        ask_before_acting: askBeforeActing,
      });
      setOpenNew(false);
      setPromptInput("");
      setNameInput("");
      setSummaryLine("");
      setAskBeforeActing(true);
      await load();
    } catch {
      setError("Could not create scheduled task.");
    } finally {
      setSaving(false);
    }
  };

  const handleToggle = async (t: ScheduledTask, on: boolean) => {
    try {
      await api.setEnabled(t.id, on);
      setTasks((prev) => prev.map((item) => (item.id === t.id ? { ...item, enabled: on, status: on ? "active" : "paused" } : item)));
    } catch {
      setError("Could not update task status.");
    }
  };

  const handleRunNow = async (t: ScheduledTask) => {
    try {
      await api.runNow(t.id);
      await load();
    } catch {
      setError("Could not trigger task run.");
    }
  };

  const handleDelete = async (t: ScheduledTask) => {
    try {
      await api.removeScheduled(t.id);
      setTasks((prev) => prev.filter((item) => item.id !== t.id));
    } catch {
      setError("Could not delete task.");
    }
  };

  return (
    <Page
      title="Scheduled"
      subtitle="Recurring tasks the assistant performs for you on a schedule."
      actions={
        <Button variant="primary" size="md" onClick={() => setOpenNew(true)}>
          <Plus className="mr-1.5 size-4" />
          New
        </Button>
      }
    >
      {error && <p role="alert" className="text-sm font-medium text-danger">{error}</p>}

      {loading ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : tasks.length === 0 ? (
        <PageEmpty
          icon={CalendarClock}
          title="Nothing scheduled yet"
          action={
            <Button variant="primary" size="md" onClick={() => setOpenNew(true)}>
              <Plus className="mr-1.5 size-4" />
              Schedule your first task
            </Button>
          }
        >
          Ask for something to happen every morning or week, and it shows here.
        </PageEmpty>
      ) : (
        <SettingGroup title="Active schedules">
          {tasks.map((t) => {
            const cronSummary = describe({ kind: t.kind ?? "cron", expression: t.cron_expression });
            return (
              <SettingRow
                key={t.id}
                label={t.name}
                description={
                  <span className="flex flex-col gap-0.5">
                    <span>{cronSummary}</span>
                    <span className="text-2xs text-muted">Next run: {formatNextRun(t.next_run_at)}</span>
                  </span>
                }
              >
                <div className="flex items-center gap-3">
                  <Switch
                    label={`Enable ${t.name}`}
                    checked={t.enabled}
                    onChange={(checked) => void handleToggle(t, checked)}
                  />

                  <Menu>
                    <MenuTrigger asChild>
                      <Button size="icon" variant="ghost" aria-label={`Options for ${t.name}`}>
                        <MoreVertical className="size-4" />
                      </Button>
                    </MenuTrigger>
                    <MenuContent align="end">
                      <MenuItem onClick={() => void handleRunNow(t)}>
                        <Play className="mr-2 size-4" />
                        Run now
                      </MenuItem>
                      <MenuItem tone="danger" onClick={() => void handleDelete(t)}>
                        <Trash2 className="mr-2 size-4" />
                        Delete
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                </div>
              </SettingRow>
            );
          })}
        </SettingGroup>
      )}

      <Dialog open={openNew} onOpenChange={setOpenNew}>
        <DialogContent title="New scheduled task" description="Describe what should happen, and when.">
          <form onSubmit={(e) => void handleSave(e)} className="space-y-4">
            <div>
              <label htmlFor="task-prompt" className="block text-xs font-semibold uppercase tracking-wider text-muted">
                What should happen, and when?
              </label>
              <Textarea
                id="task-prompt"
                rows={3}
                required
                value={promptInput}
                onChange={(e) => setPromptInput(e.target.value)}
                onBlur={() => void handleBlurParse()}
                placeholder="e.g. Every weekday at 8:00 AM, summarise what needs my attention today"
                className="mt-1.5"
              />
              {parsing && <p className="mt-1 text-xs text-muted">Checking schedule terms…</p>}
              {summaryLine && !parsing && (
                <p className="mt-1.5 text-xs text-foreground font-medium flex items-center gap-1.5">
                  <Check className="size-3.5 text-success" />
                  {summaryLine}
                </p>
              )}
            </div>

            <div>
              <label htmlFor="task-name" className="block text-xs font-semibold uppercase tracking-wider text-muted">
                Name (optional)
              </label>
              <input
                id="task-name"
                type="text"
                value={nameInput}
                onChange={(e) => setNameInput(e.target.value)}
                placeholder="Daily briefing"
                className="mt-1.5 h-control-md w-full rounded-lg border border-border bg-background px-3 text-sm text-foreground placeholder:text-muted focus-visible:outline-2 focus-visible:outline-accent"
              />
            </div>

            <div className="flex items-center justify-between py-1">
              <div>
                <p className="text-sm font-medium text-foreground">Ask me before acting</p>
                <p className="text-xs text-muted">Pause and request confirmation before taking actions</p>
              </div>
              <Switch
                label="Ask me before acting"
                checked={askBeforeActing}
                onChange={setAskBeforeActing}
              />
            </div>

            <DialogFooter className="mt-6">
              <DialogClose asChild>
                <Button type="button" variant="secondary">
                  Cancel
                </Button>
              </DialogClose>
              <Button type="submit" variant="primary" disabled={!promptInput.trim() || saving}>
                {saving ? "Saving…" : "Save"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Page>
  );
}
