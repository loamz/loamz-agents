import { formatTime, type ImportJob } from "@/src/lib/api";

export type ImportState = ImportJob["state"];

export const importStateText: Record<ImportState, string> = {
  running: "Importing",
  succeeded: "Ready",
  failed: "Failed",
};

/** Import polling interval while an import job is running. */
export const POLL_MS = 1000;

export const isImportBusy = (job: ImportJob): boolean => job.state === "running";

export function lastIndexed(ms: number | null | undefined): string {
  return ms ? formatTime(ms) : "—";
}

/** The files an import left out, as a person reads them: how many, the first few with why, and how many more there are. */
export function leftOut(job: ImportJob): {
  count: number;
  files: { path: string; reason: string }[];
  more: number;
} {
  const files = job.left_out ?? [];
  const count = job.left_out_total ?? files.length;
  return { count, files, more: Math.max(0, count - files.length) };
}

/** Files that were partially indexed (e.g. unread pages), with how many more were truncated. */
export function incompleteFiles(job: ImportJob): {
  count: number;
  files: { path: string; unread_pages: number[] }[];
  more: number;
} {
  const files = job.incomplete ?? [];
  const count = job.incomplete_total ?? files.length;
  return { count, files, more: Math.max(0, count - files.length) };
}
