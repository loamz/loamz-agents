"use client";

import { useState } from "react";
import { CheckCircle2, ChevronDown, ChevronRight, Loader2, Wrench, XCircle } from "lucide-react";
import { cn } from "@/src/design";

export interface ToolStepItem {
  id: string;
  name: string;
  arguments: unknown;
  status: "running" | "done" | "error";
  output?: string;
}

export function ToolStep({ step }: { step: ToolStepItem }) {
  const [open, setOpen] = useState(false);

  return (
    <div className="my-1.5 rounded-lg border border-border bg-step text-xs">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex h-8 w-full cursor-pointer items-center gap-2 px-2.5 text-left transition-colors hover:bg-card-hover"
      >
        {open ? <ChevronDown className="shrink-0 text-muted" /> : <ChevronRight className="shrink-0 text-muted" />}
        <Wrench className="shrink-0 text-muted" />
        <span className="truncate font-mono font-medium text-foreground">{step.name}</span>
        <span className="ml-auto flex items-center gap-1.5 text-2xs">
          {step.status === "running" && (
            <>
              <Loader2 className="animate-spin text-accent" />
              <span className="text-muted">Running</span>
            </>
          )}
          {step.status === "done" && (
            <>
              <CheckCircle2 className="text-success" />
              <span className="text-success">Done</span>
            </>
          )}
          {step.status === "error" && (
            <>
              <XCircle className="text-danger" />
              <span className="text-danger">Failed</span>
            </>
          )}
        </span>
      </button>
      {open && (
        <div className="space-y-2 border-t border-border/70 px-3 py-2 font-mono text-2xs">
          <div>
            <div className="mb-1 text-muted">Arguments</div>
            <pre className="max-h-40 overflow-auto rounded bg-code p-2 text-code-foreground">
              {typeof step.arguments === "string"
                ? step.arguments
                : JSON.stringify(step.arguments ?? {}, null, 2)}
            </pre>
          </div>
          {step.output !== undefined && (
            <div>
              <div className={cn("mb-1", step.status === "error" ? "text-danger" : "text-muted")}>
                Output
              </div>
              <pre className="max-h-56 overflow-auto whitespace-pre-wrap rounded bg-code p-2 text-code-foreground">
                {step.output || "(empty)"}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
