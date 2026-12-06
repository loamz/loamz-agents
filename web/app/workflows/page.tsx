import { Suspense } from "react";
import { WorkflowsWorkspace } from "@/src/components/workflows/WorkflowsWorkspace";

export default function WorkflowsPage() {
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          Loading workflows…
        </div>
      }
    >
      <WorkflowsWorkspace />
    </Suspense>
  );
}
