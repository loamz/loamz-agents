import { Loader2 } from "lucide-react";
import { Badge, Button, DetailBlock, DetailRow, Section } from "@/src/design";
import { type ImportJob } from "@/src/lib/api";
import { importStateText, incompleteFiles, isImportBusy, leftOut } from "./state";

function ImportStatusMark({ state }: { state: ImportJob["state"] }) {
  if (state === "running") {
    return (
      <Loader2
        className="icon-free size-3.5 shrink-0 animate-spin text-accent"
        role="img"
        aria-label={importStateText[state]}
      />
    );
  }
  const tone = state === "succeeded" ? "bg-success" : "bg-danger";
  return (
    <span
      role="img"
      aria-label={importStateText[state]}
      className={`inline-block size-2.5 shrink-0 rounded-full ${tone}`}
    />
  );
}

function LeftOutList({ job }: { job: ImportJob }) {
  const { count, files, more } = leftOut(job);
  if (!count) return null;
  return (
    <div role="status" className="space-y-1 text-xs">
      <p className="font-medium text-danger">
        {count.toLocaleString()} {count === 1 ? "file was" : "files were"} left out:
      </p>
      <ul className="list-inside list-disc space-y-0.5 text-muted">
        {files.map((f) => (
          <li key={f.path}>
            <span className="font-mono text-foreground">{f.path}</span>: {f.reason}
          </li>
        ))}
        {more > 0 && <li>and {more.toLocaleString()} more</li>}
      </ul>
    </div>
  );
}

function IncompleteList({ job }: { job: ImportJob }) {
  const { count, files, more } = incompleteFiles(job);
  if (!count) return null;
  return (
    <div role="status" className="space-y-1 text-xs">
      <p className="font-medium text-warning">
        {count.toLocaleString()} {count === 1 ? "file has" : "files have"} unread pages:
      </p>
      <ul className="list-inside list-disc space-y-0.5 text-muted">
        {files.map((f) => (
          <li key={f.path}>
            <span className="font-mono text-foreground">{f.path}</span> — unread pages{" "}
            {f.unread_pages.join(", ")}
          </li>
        ))}
        {more > 0 && <li>and {more.toLocaleString()} more</li>}
      </ul>
    </div>
  );
}

export function ImportDetails({ job }: { job: ImportJob }) {
  return (
    <DetailBlock title="Last import">
      <DetailRow label="State">
        <span className="inline-flex items-center gap-2">
          <ImportStatusMark state={job.state} />
          {importStateText[job.state]}
        </span>
      </DetailRow>
      <DetailRow label="Indexed">{job.indexed.toLocaleString()}</DetailRow>
      <DetailRow label="Unchanged">{job.unchanged.toLocaleString()}</DetailRow>
      {job.incomplete_total > 0 && (
        <DetailRow label="Incomplete">{job.incomplete_total.toLocaleString()}</DetailRow>
      )}
      {job.left_out_total > 0 && <DetailRow label="Left out">{job.left_out_total.toLocaleString()}</DetailRow>}
    </DetailBlock>
  );
}

export function ImportReport({ job, onDismiss }: { job: ImportJob; onDismiss: () => void }) {
  return (
    <Section
      title={
        isImportBusy(job)
          ? `Importing ${job.done} of ${job.total}`
          : job.state === "failed"
            ? "Import stopped"
            : "Import summary"
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="success">{job.indexed} indexed</Badge>
            {job.unchanged > 0 && <Badge>{job.unchanged} unchanged</Badge>}
            {job.incomplete_total > 0 && <Badge tone="warning">{job.incomplete_total} incomplete</Badge>}
            {job.left_out_total > 0 && <Badge tone="danger">{job.left_out_total} left out</Badge>}
          </div>
          <Button size="sm" variant="ghost" onClick={onDismiss}>
            Dismiss
          </Button>
        </div>
        {job.error && (
          <p role="alert" className="text-xs text-danger">
            {job.error}
          </p>
        )}
        <IncompleteList job={job} />
        <LeftOutList job={job} />
      </div>
    </Section>
  );
}
