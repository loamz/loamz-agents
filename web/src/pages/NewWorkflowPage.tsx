import { useState } from "react";
import { WorkflowEditor } from "@/src/components/workflows/WorkflowEditor";
import { Page, toast } from "@/src/design";
import { formatProblem, type WorkflowDefinition } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useRouter } from "@/src/lib/router";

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
    <Page title="New workflow" onBack={() => router.push("/workflows")}>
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
    </Page>
  );
}
