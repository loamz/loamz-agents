"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { ArrowLeft } from "lucide-react";
import { toast } from "@/src/design";
import { WorkflowEditor } from "@/src/components/workflows/WorkflowEditor";
import { formatProblem, type WorkflowDefinition } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export default function NewWorkflowPage() {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [name, setName] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const handleCreate = async (definition: WorkflowDefinition) => {
    if (!api || !name.trim()) return;
    setSubmitting(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflows", {
        params: { path: { ws: workspace } },
        body: { name: name.trim(), definition },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create workflow"));
        return;
      }
      toast.success(`Created ${res.data.name}`);
      router.replace(`/workflows?id=${encodeURIComponent(res.data.id)}`);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center gap-2.5 border-b border-border px-4">
        <Link
          href="/workflows"
          aria-label="Back to Workflows"
          className="flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
        >
          <ArrowLeft />
        </Link>
        <h1 className="text-sm font-semibold text-foreground">Create workflow</h1>
      </header>
      <div className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-2xl">
          <WorkflowEditor
            name={name}
            onNameChange={setName}
            nameEditable={true}
            initial={{ steps: [] }}
            submitLabel="Create workflow"
            submitting={submitting}
            onSubmit={handleCreate}
            onCancel={() => router.push("/workflows")}
          />
        </div>
      </div>
    </div>
  );
}
