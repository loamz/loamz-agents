import { Badge, Button, DetailBlock, DetailRow, SettingGroup, SettingRow } from "@/src/design";
import { type AgentDetail, type VersionView } from "@/src/lib/api";
import { partsCount } from "./parts";
import { formatTime } from "./agentTime";

interface VersionProps {
  detail: AgentDetail;
  handlePublish: (version: number) => Promise<void>;
}

export function AgentMetadata({ detail, handlePublish }: VersionProps) {
  const latestVersion: VersionView | undefined = detail?.versions[0];
  return (
    <>
      <DetailBlock title="Metadata">
        <DetailRow label="Status">
          {detail.published_version > 0 ? `Published v${detail.published_version}` : "Draft"}
        </DetailRow>
        <DetailRow label="Latest">
          <span className="font-mono">v{detail.latest_version}</span>
        </DetailRow>
        <DetailRow label="Owner">{detail.mine ? "You" : "Shared"}</DetailRow>
        <DetailRow label="Created">{formatTime(detail.created_ms)}</DetailRow>
        <DetailRow label="Updated">{formatTime(detail.updated_ms)}</DetailRow>
        <DetailRow label="Tools">{latestVersion?.tools.length ?? 0}</DetailRow>
        <DetailRow label="Knowledge">{latestVersion?.knowledge?.length ?? 0}</DetailRow>
        <DetailRow label="Data access">{partsCount(latestVersion?.connections)}</DetailRow>
      </DetailBlock>

      <DetailBlock title={`Versions (${detail.versions.length})`}>
        <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
          {detail.versions.map((version) => {
            const isPublished = version.version === detail.published_version;
            return (
              <div key={version.version} className="px-3 py-2.5 text-xs transition-colors hover:bg-card-hover">
                <div className="flex min-h-control-sm items-center justify-between gap-2">
                  <span className="font-mono font-semibold text-foreground">v{version.version}</span>
                  {isPublished ? (
                    <Badge tone="success">Published</Badge>
                  ) : (
                    detail.mine && (
                      <Button size="sm" variant="ghost" onClick={() => void handlePublish(version.version)}>
                        Publish
                      </Button>
                    )
                  )}
                </div>
                <div className="mt-0.5 text-2xs text-muted">{formatTime(version.created_ms)}</div>
                <div className="mt-1 flex flex-wrap gap-1.5 text-2xs text-muted">
                  <span>{version.tools.length} tools</span>
                  <span aria-hidden>·</span>
                  <span>{partsCount(version.connections)} data sources</span>
                </div>
              </div>
            );
          })}
        </div>
      </DetailBlock>
    </>
  );
}
export function VersionHistory({ detail, handlePublish }: VersionProps) {
  return (
    <SettingGroup title="Version history" description="Every saved snapshot of this agent.">
      {detail.versions.map((version) => {
        const isPublished = version.version === detail.published_version;
        return (
          <SettingRow
            key={version.version}
            label={`v${version.version}`}
            description={`${formatTime(version.created_ms)} · ${version.tools.length} tools · ${version.knowledge.length} knowledge · ${partsCount(version.connections)} data sources`}
          >
            {isPublished ? (
              <Badge tone="success">Published</Badge>
            ) : (
              detail.mine && (
                <Button size="sm" variant="secondary" onClick={() => void handlePublish(version.version)}>
                  Publish
                </Button>
              )
            )}
          </SettingRow>
        );
      })}
    </SettingGroup>
  );
}
