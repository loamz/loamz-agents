import { useCallback, useState } from "react";
import { LoadError } from "@/src/components/LoadError";
import { AgentForm, type AgentFormValues } from "@/src/components/agents/AgentForm";
import { Page, toast } from "@/src/design";
import { formatProblem, type Listing } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { requireData, useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

export default function NewAgentPage() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const marketId = searchParams.get("market");
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [submitting, setSubmitting] = useState(false);
  const [template, setTemplate] = useState<Listing | null>(null);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api || !marketId) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/marketplace/{item}", {
        params: { path: { ws: workspace, item: marketId } },
      });
      if (isCurrent()) setTemplate(requireData(res, "Could not load the template"));
    },
    [api, workspace, marketId],
  );
  const { error, reload } = useWorkspaceLoad(!!api && !!marketId, read);

  const handleCreate = async (values: AgentFormValues) => {
    if (!api) return;
    setSubmitting(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/agents", {
        params: { path: { ws: workspace } },
        body: {
          name: values.name,
          instructions: values.instructions,
          tools: values.tools,
          connections: values.connections,
          knowledge: values.knowledge,
          skills: values.skills,
        },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create agent"));
        return;
      }
      toast.success(`Created ${res.data.name}`);
      router.replace(`/agents/?id=${encodeURIComponent(res.data.id)}`);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Page title="New agent" onBack={() => router.push("/agents")}>
      {error ? (
        <LoadError message={error} retry={reload} />
      ) : marketId && !template ? (
        <p className="text-sm text-muted">Loading the template…</p>
      ) : (
        <AgentForm
          initial={{
            name: template?.agent_name || template?.name || "",
            instructions: template?.instructions ?? "",
            tools: [],
            connections: {},
            knowledge: [],
            skills: [],
          }}
          nameEditable={true}
          submitLabel="Create agent"
          submitting={submitting}
          onSubmit={handleCreate}
          onCancel={() => router.push("/agents")}
        />
      )}
    </Page>
  );
}
