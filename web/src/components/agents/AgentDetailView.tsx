import { LoadError } from "../LoadError";
import { useState } from "react";
import { useAuth } from "@/src/lib/auth";
import { DeploymentsTab } from "../deployments/DeploymentsTab";
import { AgentPlayground } from "./AgentPlayground";
import { Link, useRouter, useSearchParams } from "@/src/lib/router";
import {
  Body,
  Button,
  Section,
  SettingGroup,
  SettingRow,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  WithRail,
} from "@/src/design";
import { type AgentDetail, type VersionView } from "@/src/lib/api";
import { partsText } from "./parts";
import { AgentForm } from "./AgentForm";
import { AlwaysOnTab } from "./AlwaysOnTab";
import { AgentHeader } from "./AgentHeader";
import { useAgent } from "./useAgent";
import { AgentMetadata, VersionHistory } from "./AgentVersions";

export function AgentDetailView({ agentId }: { agentId: string }) {
  const router = useRouter();
  const requested = useSearchParams().get("tab");
  const tab =
    requested && ["versions", "always-on", "deployments"].includes(requested) ? requested : "definition";
  const setTab = (value: string) =>
    router.replace("/agents?" + new URLSearchParams({ id: agentId, tab: value }));
  const [testing, setTesting] = useState(false);
  const { workspace } = useAuth();
  const {
    detail,
    loading,
    error: loadError,
    reload: load,
    saving,
    handleSaveVersion,
    handlePublish,
    handleDelete,
  } = useAgent(agentId);

  if (loadError) return <LoadError message={loadError} retry={load} />;
  if (loading && !detail) {
    return <div className="flex h-full items-center justify-center text-sm text-muted">Loading agent…</div>;
  }

  if (!detail) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-6">
        <p className="text-sm text-muted">Agent not found.</p>
        <Link href="/agents/">
          <Button variant="secondary">Back to Agents</Button>
        </Link>
      </div>
    );
  }

  return (
    <div className="@container flex h-full min-h-0">
      <div className={testing ? "hidden min-w-0 flex-1 @4xl:block" : "min-w-0 flex-1"}>
        <Body>
          <AgentHeader
            testing={testing}
            managing={tab === "deployments"}
            onTry={() => setTesting(!testing)}
            detail={detail}
            handlePublish={handlePublish}
            handleDelete={handleDelete}
          />
          <WithRail
            rail={
              !testing &&
              tab === "definition" && <AgentMetadata detail={detail} handlePublish={handlePublish} />
            }
          >
            <Tabs value={tab} onValueChange={setTab} className="space-y-4">
              <TabsList variant="line" className="gap-3 @lg:gap-5 [&>button]:text-xs @lg:[&>button]:text-sm">
                <TabsTrigger value="definition">Definition</TabsTrigger>
                <TabsTrigger value="versions">
                  Versions <span className="hidden @lg:inline">({detail.versions.length})</span>
                </TabsTrigger>
                <TabsTrigger value="always-on">Automation</TabsTrigger>
                <TabsTrigger value="deployments">Deployments</TabsTrigger>
              </TabsList>

              <TabsContent value="definition">
                <Definition detail={detail} saving={saving} handleSaveVersion={handleSaveVersion} />
              </TabsContent>
              <TabsContent value="versions">
                <VersionHistory detail={detail} handlePublish={handlePublish} />
              </TabsContent>

              <TabsContent value="always-on">
                <AlwaysOnTab agent={detail} />
              </TabsContent>
              <TabsContent value="deployments">
                <DeploymentsTab agent={detail} />
              </TabsContent>
            </Tabs>
          </WithRail>
        </Body>
      </div>
      {testing && (
        <AgentPlayground
          key={[workspace, detail.id, detail.latest_version].join("/")}
          name={detail.name}
          agentId={detail.id}
          version={detail.latest_version}
          close={() => setTesting(false)}
        />
      )}
    </div>
  );
}

function SharedAgentDefinition({ latestVersion }: { latestVersion: VersionView | undefined }) {
  return (
    <div className="space-y-6">
      <Section title="Instructions">
        <p className="whitespace-pre-wrap text-sm text-foreground">
          {latestVersion?.instructions || "No instructions."}
        </p>
      </Section>
      <SettingGroup title="Capabilities & Data access">
        <SettingRow label="Tools" description="Functions this agent may call.">
          <span className="text-xs text-muted">
            {latestVersion?.tools.length ? latestVersion.tools.join(", ") : "None"}
          </span>
        </SettingRow>
        <SettingRow label="Skills" description="Reusable skills attached to this agent.">
          <span className="text-xs text-muted">
            {latestVersion?.skills.length ? latestVersion.skills.join(", ") : "None"}
          </span>
        </SettingRow>
        <SettingRow label="Knowledge" description="Collections searched by this agent.">
          <span className="text-xs text-muted">
            {latestVersion?.knowledge?.length ? latestVersion.knowledge.join(", ") : "None"}
          </span>
        </SettingRow>
        <SettingRow label="Data access" description="What this agent may read of the connected systems.">
          <span className="text-xs text-muted">
            {partsText(latestVersion?.connections) || "None (reads no data)"}
          </span>
        </SettingRow>
      </SettingGroup>
    </div>
  );
}

function Definition({
  detail,
  saving,
  handleSaveVersion,
}: { detail: AgentDetail } & Pick<ReturnType<typeof useAgent>, "saving" | "handleSaveVersion">) {
  const latestVersion = detail.versions[0];
  return detail.mine ? (
    <AgentForm
      key={`${detail.id}:${latestVersion?.version}`}
      initial={{
        name: detail.name,
        instructions: latestVersion?.instructions ?? "",
        tools: latestVersion?.tools ?? [],
        connections: latestVersion?.connections ?? {},
        knowledge: latestVersion?.knowledge ?? [],
        skills: latestVersion?.skills ?? [],
      }}
      nameEditable={false}
      submitLabel="Save new version"
      submitting={saving}
      onSubmit={handleSaveVersion}
    />
  ) : (
    <SharedAgentDefinition latestVersion={latestVersion} />
  );
}
