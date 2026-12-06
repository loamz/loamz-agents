import { Suspense } from "react";
import { AgentsWorkspace } from "@/src/components/agents/AgentsWorkspace";

export default function AgentsPage() {
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          Loading agents…
        </div>
      }
    >
      <AgentsWorkspace />
    </Suspense>
  );
}
