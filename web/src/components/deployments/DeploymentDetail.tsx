import { useSearchParams, useRouter } from "@/src/lib/router";
import { ArrowLeft } from "lucide-react";
import { Badge, Button, Tabs, TabsList, TabsTrigger, TabsContent } from "@/src/design";
import { AGENTS_API_BASE, type AgentDetail } from "@/src/lib/api";
import { LoadError } from "../LoadError";
import { useDeployment } from "./useDeployment";
import type { Deployment, DeploymentApi } from "./api";
import { DeploymentOverview } from "./DeploymentOverview";
import { DeploymentKeys } from "./DeploymentKeys";
import { DeploymentAccess } from "./DeploymentAccess";
import { DeploymentUsage } from "./DeploymentUsage";
import { IntegrationExamples } from "./IntegrationExamples";

export function StateBadge({ deployment }: { deployment: Deployment }) {
  return deployment.state === "on" ? <Badge tone="success">On</Badge> : <Badge>Off</Badge>;
}

interface Props {
  api: DeploymentApi;
  id: string;
  agent: AgentDetail;
  back: () => void;
}

export function DeploymentDetail({ api, id, agent, back }: Props) {
  const actions = useDeployment(api, id);
  const params = useSearchParams();
  const router = useRouter();
  const requested = params.get("section");
  const tab = requested && ["access", "integration", "usage"].includes(requested) ? requested : "overview";
  const setTab = (value: string) => {
    const next = new URLSearchParams(params);
    next.set("section", value);
    router.replace("/agents?" + next);
  };
  const deployment = actions.data;
  const goBack = (
    <Button size="sm" variant="ghost" onClick={back}>
      <ArrowLeft />
      All deployments
    </Button>
  );
  if (actions.error)
    return (
      <>
        {goBack}
        <LoadError message={actions.error} retry={actions.reload} />
      </>
    );
  if (!deployment) return <p role="status">Loading deployment…</p>;
  if (deployment.agent_id !== agent.id)
    return (
      <>
        {goBack}
        <p>This deployment belongs to another agent.</p>
      </>
    );
  const endpoint = new URL(AGENTS_API_BASE + deployment.endpoint, window.location.origin).href;
  const props = { deployment, actions };
  return (
    <div className="space-y-3">
      {goBack}
      <div className="flex items-center gap-2">
        <h2 className="truncate text-base font-semibold">{deployment.name}</h2>
        {deployment.access && <Badge>v{deployment.access.version}</Badge>}
        <StateBadge deployment={deployment} />
      </div>
      <Tabs value={tab} onValueChange={setTab} className="space-y-4">
        <TabsList className="flex w-fit max-w-full overflow-x-auto whitespace-nowrap [&>button]:px-1.5 [&>button]:text-2xs @lg:[&>button]:px-3 @lg:[&>button]:text-xs">
          <TabsTrigger value="overview">Overview</TabsTrigger>
          <TabsTrigger value="access">Access</TabsTrigger>
          <TabsTrigger value="integration">Integration</TabsTrigger>
          {(deployment.allowed.limits || deployment.allowed.usage) && (
            <TabsTrigger value="usage">Limits & usage</TabsTrigger>
          )}
        </TabsList>
        <TabsContent value="overview">
          <DeploymentOverview {...props} endpoint={endpoint} back={back} navigate={setTab} />
        </TabsContent>
        <TabsContent
          value="access"
          className="grid items-start gap-5 @3xl:grid-cols-[minmax(0,1fr)_minmax(16rem,36%)]"
        >
          <DeploymentAccess {...props} agent={agent} />
          {deployment.allowed.keys && <DeploymentKeys {...props} />}
        </TabsContent>
        <TabsContent value="integration">
          <IntegrationExamples endpoint={endpoint} />
        </TabsContent>
        {(deployment.allowed.usage || deployment.allowed.limits) && (
          <TabsContent value="usage">
            <DeploymentUsage {...props} />
          </TabsContent>
        )}
      </Tabs>
    </div>
  );
}
