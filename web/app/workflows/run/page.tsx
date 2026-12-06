import { Suspense } from "react";
import { WorkflowRunView } from "@/src/components/workflows/WorkflowRunView";

export default function WorkflowRunPage() {
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          Loading run…
        </div>
      }
    >
      <WorkflowRunView />
    </Suspense>
  );
}
