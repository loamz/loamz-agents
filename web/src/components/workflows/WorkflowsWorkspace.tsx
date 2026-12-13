import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { Plus, Waypoints } from "lucide-react";
import { Badge, Button, DataTable, Page, PageEmpty, type Column } from "@/src/design";
import { formatTime, type WorkflowView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { WorkflowDetailView } from "./WorkflowDetailView";
import { CreateWorkflowDialog } from "./CreateWorkflowDialog";

export function WorkflowsWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("id");

  const [creating, setCreating] = useState(false);
  const { workflows, loading, load, loadError } = useWorkflowList(selectedId);
  if (selectedId) {
    return <WorkflowDetailView workflowId={selectedId} />;
  }

  return (
    <Page
      title="Workflows"
      subtitle="Steps that run in order: an agent does something, a person approves."
      actions={
        <Button variant="primary" onClick={() => setCreating(true)}>
          <Plus />
          <span>New workflow</span>
        </Button>
      }
    >
      {loadError ? (
        <LoadError message={loadError} retry={load} />
      ) : loading && workflows.length === 0 ? (
        <p className="text-sm text-muted">Loading workflows…</p>
      ) : workflows.length === 0 ? (
        <PageEmpty
          icon={Waypoints}
          title="No workflows yet"
          action={
            <Button variant="primary" onClick={() => setCreating(true)}>
              <Plus />
              <span>New workflow</span>
            </Button>
          }
        >
          Make one: pick an agent, then add an approval step after it.
        </PageEmpty>
      ) : (
        <DataTable
          rows={workflows}
          columns={columns}
          rowKey={(workflow) => workflow.id}
          onOpen={(workflow) => router.push(`/workflows?id=${encodeURIComponent(workflow.id)}`)}
        />
      )}

      <CreateWorkflowDialog
        open={creating}
        onOpenChange={setCreating}
        onCreated={(workflow) => router.push(`/workflows?id=${encodeURIComponent(workflow.id)}`)}
      />
    </Page>
  );
}

const columns: Column<WorkflowView>[] = [
  {
    key: "name",
    header: "Name",
    width: "fill",
    cell: (workflow) => <span className="font-medium text-foreground">{workflow.name}</span>,
  },
  {
    key: "status",
    header: "State",
    cell: (workflow) =>
      workflow.published_version > 0 ? <Badge tone="success">Published</Badge> : <Badge>Draft</Badge>,
  },
  {
    key: "published",
    header: "Published",
    cell: (workflow) => (
      <span className="tabular-nums text-muted">
        {workflow.published_version > 0 ? `v${workflow.published_version}` : "—"}
      </span>
    ),
  },
  {
    key: "latest",
    header: "Latest",
    cell: (workflow) => <span className="tabular-nums text-muted">v{workflow.latest_version}</span>,
  },
  {
    key: "updated",
    header: "Changed",
    cell: (workflow) => <span className="text-muted">{formatTime(workflow.updated_ms)}</span>,
  },
];

function useWorkflowList(selectedId: string | null) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [workflows, setWorkflows] = useState<WorkflowView[]>([]);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/workflows", {
        params: { path: { ws: workspace } },
      });
      if (isCurrent()) setWorkflows(requireData(result, "Could not load workflows").items);
    },
    [api, workspace],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api && !selectedId, read);
  return { workflows, loading, load, loadError };
}
