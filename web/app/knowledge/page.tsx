import { Suspense } from "react";
import { KnowledgeWorkspace } from "@/src/components/knowledge/KnowledgeWorkspace";

export default function KnowledgePage() {
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          Loading knowledge…
        </div>
      }
    >
      <KnowledgeWorkspace />
    </Suspense>
  );
}
