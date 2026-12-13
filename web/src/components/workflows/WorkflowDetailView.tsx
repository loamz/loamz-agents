import { LoadError } from "../LoadError";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { useMemo } from "react";
import { ShieldCheck, Waypoints } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  ObjectHeader,
  PageEmpty,
  Section,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from "@/src/design";
import type { WorkflowDetail } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";
import { ToolAccessPanel } from "./ToolAccessPanel";
import { RunsTab } from "./RunsTab";
import { TriggersTab } from "./TriggersTab";
import { VersionsTab } from "./VersionsTab";
import { WorkflowEditor } from "./WorkflowEditor";
import { useWorkflow } from "./useWorkflow";
import { RunWorkflowDialog, useRunWorkflowDialog } from "./RunWorkflowDialog";
import { WorkflowHeader } from "./WorkflowHeader";

type DetailTab = "steps" | "runs" | "triggers" | "versions";

export function WorkflowDetailView({ workflowId }: { workflowId: string }) {
  const router = useRouter();
  const { tab, setTab, runParam } = useWorkflowTab(workflowId);
  const workflow = useWorkflow(workflowId);
  const { detail, agents, loading, handlePublish, handleDelete } = workflow;
  const dialog = useRunWorkflowDialog(detail);
  const agentNames = useMemo(() => Object.fromEntries(agents.map((agent) => [agent.id, agent.name])), [agents]);

  const back = () => router.push("/workflows");

  if (workflow.error) return <LoadError message={workflow.error} retry={workflow.reload} />;
  if (!detail) return <MissingWorkflow loading={loading} back={back} />;
  return (
    <Body>
      <WorkflowHeader
        detail={detail}
        back={back}
        onRun={() => dialog.setRunOpen(true)}
        handlePublish={handlePublish}
        handleDelete={handleDelete}
      />

      <Tabs
        value={tab}
        onValueChange={(v) => setTab(v as DetailTab)}
        className="flex min-h-0 flex-1 flex-col gap-4"
      >
        <TabsList variant="line">
          <TabsTrigger value="steps">Steps</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="triggers">Triggers</TabsTrigger>
          <TabsTrigger value="versions">
            Versions
            {detail.published_version > 0 ? (
              <Badge className="ml-1.5">v{detail.published_version}</Badge>
            ) : null}
          </TabsTrigger>
        </TabsList>

        <TabsContent value="steps" className="space-y-6">
          <WorkflowSteps detail={detail} workflow={workflow} />
        </TabsContent>

        <TabsContent value="runs">
          <RunsTab workflow={detail} agentNames={agentNames} initialRunId={runParam} />
        </TabsContent>

        <TabsContent value="triggers">
          <TriggersTab workflow={detail} />
        </TabsContent>

        <TabsContent value="versions">
          <VersionsTab workflow={detail} agentNames={agentNames} onPublish={handlePublish} />
        </TabsContent>
      </Tabs>

      <RunWorkflowDialog detail={detail} dialog={dialog} />
    </Body>
  );
}

function WorkflowSteps({
  detail,
  workflow,
}: {
  detail: WorkflowDetail;
  workflow: ReturnType<typeof useWorkflow>;
}) {
  const { isWorkspaceAdmin } = useAuth();
  const { agents, saving, handleSaveVersion, handlePublish } = workflow;
  return (
    <>
      <WorkflowEditor
        key={`${detail.id}:${detail.latest_version}`}
        readOnly={!detail.mine}
        name={detail.name}
        nameEditable={false}
        initial={detail.definition ?? { steps: [] }}
        submitLabel="Save draft"
        submitting={saving}
        onSubmit={handleSaveVersion}
        onPublish={detail.mine ? () => handlePublish(detail.latest_version) : undefined}
        agents={agents}
      />

      {isWorkspaceAdmin && (
        <Section
          title="Tool and data access"
          description="Until a version is approved, its agents answer without tools or knowledge. Once approved, whoever can start the workflow can make its agents use them, with the secrets of the workspace's connections."
        >
          <div className="space-y-4">
            <div className="flex items-center gap-1.5 text-xs font-medium text-muted">
              <ShieldCheck className="size-4" />
              <span>Approval status</span>
            </div>
            <ToolAccessPanel
              workflowId={detail.id}
              version={detail.published_version || detail.latest_version}
              running
            />
            {detail.published_version > 0 && detail.latest_version > detail.published_version && (
              <ToolAccessPanel workflowId={detail.id} version={detail.latest_version} running={false} />
            )}
          </div>
        </Section>
      )}
    </>
  );
}

function MissingWorkflow({ loading, back }: { loading: boolean; back: () => void }) {
  return (
    <Body>
      <ObjectHeader crumbs={[{ label: "Workflows", onClick: back }]} icon={Waypoints} title="Workflow" />
      {loading ? (
        <p className="text-sm text-muted">Loading workflow…</p>
      ) : (
        <PageEmpty
          icon={Waypoints}
          title="Workflow not found"
          action={
            <Button variant="secondary" onClick={back}>
              Back to Workflows
            </Button>
          }
        />
      )}
    </Body>
  );
}

function useWorkflowTab(workflowId: string) {
  const router = useRouter();
  const searchParams = useSearchParams();
  const tabParam = searchParams.get("tab") as DetailTab | null;
  const runParam = searchParams.get("run");

  const tab: DetailTab =
    tabParam && ["steps", "runs", "triggers", "versions"].includes(tabParam) ? tabParam : "steps";
  const setTab = (next: DetailTab) => {
    router.replace(`/workflows?id=${encodeURIComponent(workflowId)}&tab=${next}`);
  };

  return { tab, setTab, runParam };
}
