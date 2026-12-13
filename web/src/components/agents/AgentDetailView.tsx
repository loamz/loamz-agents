import { Link } from "@/src/lib/router";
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
import { type VersionView } from "@/src/lib/api";
import { partsText } from "./parts";
import { AgentForm } from "./AgentForm";
import { AlwaysOnTab } from "./AlwaysOnTab";
import { AgentHeader } from "./AgentHeader";
import { useAgent } from "./useAgent";
import { AgentMetadata, VersionHistory } from "./AgentVersions";

export function AgentDetailView({ agentId }: { agentId: string }) {
  const { detail, loading, saving, handleSaveVersion, handlePublish, handleDelete } = useAgent(agentId);
  const latestVersion: VersionView | undefined = detail?.versions[0];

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
    <Body>
      <AgentHeader detail={detail} handlePublish={handlePublish} handleDelete={handleDelete} />
      <WithRail rail={<AgentMetadata detail={detail} handlePublish={handlePublish} />}>
        <Tabs defaultValue="definition" className="space-y-4">
          <TabsList variant="line">
            <TabsTrigger value="definition">Definition</TabsTrigger>
            <TabsTrigger value="versions">Versions ({detail.versions.length})</TabsTrigger>
            <TabsTrigger value="always-on">Runs by itself</TabsTrigger>
          </TabsList>

          <TabsContent value="definition">
            {detail.mine ? (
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
            )}
          </TabsContent>

          <TabsContent value="versions">
            <VersionHistory detail={detail} handlePublish={handlePublish} />
          </TabsContent>

          <TabsContent value="always-on">
            <AlwaysOnTab agent={detail} />
          </TabsContent>
        </Tabs>
      </WithRail>
    </Body>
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
