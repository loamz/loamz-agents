import { Suspense } from "react";
import { SkillsWorkspace } from "@/src/components/skills/SkillsWorkspace";

export default function SkillsPage() {
  return (
    <Suspense fallback={<div className="flex h-full items-center justify-center text-sm text-muted">Loading skills…</div>}>
      <SkillsWorkspace />
    </Suspense>
  );
}
