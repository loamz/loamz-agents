"use client";

import { Globe } from "lucide-react";
import { Badge, Button } from "@/src/design";
import type { WorkflowDetail } from "@/src/lib/api";
import { WorkflowGraph } from "./WorkflowGraph";

export function VersionsTab({
  workflow,
  agentNames,
  onPublish,
}: {
  workflow: WorkflowDetail;
  agentNames: Record<string, string>;
  onPublish: (version: number) => Promise<void>;
}) {
  const steps = workflow.definition?.steps ?? [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card p-4">
        <div className="space-y-1">
          <div className="flex items-center gap-2">
            <span className="text-sm font-semibold text-foreground">Latest: v{workflow.latest_version}</span>
            {workflow.published_version > 0 ? (
              <Badge tone="success">Published v{workflow.published_version}</Badge>
            ) : (
              <Badge>Draft</Badge>
            )}
          </div>
          <p className="text-xs text-muted">
            {workflow.published_version > 0
              ? `Workspace members run v${workflow.published_version}.${
                  workflow.latest_version > workflow.published_version
                    ? ` v${workflow.latest_version} is saved as a draft.`
                    : ""
                }`
              : "Not published to the workspace yet."}
          </p>
        </div>

        {workflow.mine && (
          <div className="flex items-center gap-2">
            {workflow.published_version > 0 && (
              <Button size="sm" variant="secondary" onClick={() => void onPublish(0)}>
                Unpublish
              </Button>
            )}
            {workflow.latest_version > workflow.published_version && (
              <Button size="sm" variant="primary" onClick={() => void onPublish(workflow.latest_version)}>
                <Globe />
                <span>Publish v{workflow.latest_version}</span>
              </Button>
            )}
          </div>
        )}
      </div>

      <div className="space-y-2">
        <p className="text-xs font-medium text-muted">Definition preview (v{workflow.latest_version})</p>
        <WorkflowGraph steps={steps} agents={agentNames} selected={null} onSelect={() => undefined} />
      </div>
    </div>
  );
}
