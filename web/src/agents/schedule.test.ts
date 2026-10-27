import { describe as suite, expect, it } from "vitest";
import { describeSchedule, toChoice } from "./schedule";

suite("schedule helpers", () => {
  it("describes interval schedules", () => {
    expect(describeSchedule({ kind: "interval", expression: "3600" })).toBe("Every hour");
    expect(describeSchedule({ kind: "interval", expression: "7200" })).toBe("Every 2 hours");
    expect(describeSchedule({ kind: "interval", expression: "86400" })).toBe("Every day");
    expect(describeSchedule({ kind: "interval", expression: "120" })).toBe("Every 2 minutes");
    expect(describeSchedule({ kind: "interval", expression: "45" })).toBe("Every 45 seconds");
  });

  it("describes daily cron", () => {
    expect(describeSchedule({ kind: "cron", expression: "0 8 * * *" })).toBe("Daily at 8:00 AM");
    expect(describeSchedule({ kind: "cron", expression: "30 14 * * *" })).toBe("Daily at 2:30 PM");
  });

  it("describes weekdays cron", () => {
    expect(describeSchedule({ kind: "cron", expression: "0 8 * * 1-5" })).toBe("Weekdays at 8:00 AM");
  });

  it("describes weekly cron", () => {
    expect(describeSchedule({ kind: "cron", expression: "0 9 * * 1" })).toBe("Every Monday at 9:00 AM");
    expect(describeSchedule({ kind: "cron", expression: "0 16 * * 5" })).toBe("Every Friday at 4:00 PM");
  });

  it("describes monthly cron", () => {
    expect(describeSchedule({ kind: "cron", expression: "0 9 1 * *" })).toBe("Monthly on the 1st at 9:00 AM");
    expect(describeSchedule({ kind: "cron", expression: "0 9 2 * *" })).toBe("Monthly on the 2nd at 9:00 AM");
    expect(describeSchedule({ kind: "cron", expression: "0 9 3 * *" })).toBe("Monthly on the 3rd at 9:00 AM");
    expect(describeSchedule({ kind: "cron", expression: "0 9 15 * *" })).toBe("Monthly on the 15th at 9:00 AM");
  });

  it("falls back to raw expression for custom crons", () => {
    expect(describeSchedule({ kind: "cron", expression: "*/15 * * * *" })).toBe("Cron: */15 * * * *");
  });

  it("toChoice parses standard cron expressions", () => {
    const c1 = toChoice({ kind: "cron", expression: "0 8 * * *" });
    expect(c1.frequency).toBe("daily");
    expect(c1.time).toBe("08:00");

    const c2 = toChoice({ kind: "cron", expression: "30 17 * * 1-5" });
    expect(c2.frequency).toBe("weekdays");
    expect(c2.time).toBe("17:30");
  });
});
