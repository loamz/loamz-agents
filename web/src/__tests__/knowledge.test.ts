import { describe, expect, it } from "vitest";
import type { ImportJob } from "@/src/lib/api";
import { foldersFromFiles } from "../components/knowledge/paths";
import {
  importStateText,
  incompleteFiles,
  isImportBusy,
  lastIndexed,
  leftOut,
} from "../components/knowledge/state";

const baseJob: ImportJob = {
  id: "imp_1",
  volume: "vol_1",
  path: "",
  state: "succeeded",
  done: 0,
  total: 0,
  indexed: 0,
  unchanged: 0,
  left_out: [],
  left_out_total: 0,
  incomplete: [],
  incomplete_total: 0,
  error: "",
  created_ms: 1,
  finished_ms: 2,
};

describe("knowledge paths", () => {
  it("lists the unique nested folders without treating filenames as folders", () => {
    expect(
      foldersFromFiles([
        { path: "top.txt" },
        { path: "docs/policies/a.md" },
        { path: "docs/policies/b.md" },
        { path: "docs/b.md" },
      ]),
    ).toEqual(["docs", "docs/policies"]);
  });
});

describe("knowledge state", () => {
  it("reports running imports as busy and maps states to human labels", () => {
    expect(isImportBusy({ ...baseJob, state: "running" })).toBe(true);
    expect(isImportBusy({ ...baseJob, state: "succeeded" })).toBe(false);
    expect(isImportBusy({ ...baseJob, state: "failed" })).toBe(false);
    expect(importStateText.running).toBe("Importing");
    expect(importStateText.succeeded).toBe("Ready");
    expect(importStateText.failed).toBe("Failed");
  });

  it("names the files an import left out, and how many more there are, so a half-missing folder is never shown as complete", () => {
    expect(leftOut(baseJob)).toEqual({ count: 0, files: [], more: 0 });
    const withLeftOut: ImportJob = {
      ...baseJob,
      left_out_total: 60,
      left_out: [{ path: "a.pdf", reason: "protected by a password" }],
    };
    expect(leftOut(withLeftOut)).toEqual({
      count: 60,
      files: withLeftOut.left_out,
      more: 59,
    });
  });

  it("names incomplete files with unread pages, and how many more there are", () => {
    expect(incompleteFiles(baseJob)).toEqual({ count: 0, files: [], more: 0 });
    const withIncomplete: ImportJob = {
      ...baseJob,
      incomplete_total: 5,
      incomplete: [{ path: "scan.pdf", unread_pages: [12, 13] }],
    };
    expect(incompleteFiles(withIncomplete)).toEqual({
      count: 5,
      files: withIncomplete.incomplete,
      more: 4,
    });
  });

  it("formats lastIndexed timestamps and falls back to an em dash", () => {
    expect(lastIndexed(null)).toBe("—");
    expect(lastIndexed(undefined)).toBe("—");
    expect(lastIndexed(0)).toBe("—");
    expect(lastIndexed(1_700_000_000_000)).not.toBe("—");
  });
});
