import { useRouter } from "@/src/lib/router";
import { Bot, Ellipsis, Globe, Play, Trash2 } from "lucide-react";
import { Badge, Button, ObjectHeader, Menu, MenuTrigger, MenuContent, MenuItem } from "@/src/design";
import { type AgentDetail } from "@/src/lib/api";

interface AgentHeaderProps {
  detail: AgentDetail;
  onTry: () => void;
  testing: boolean;
  managing: boolean;
  handlePublish: (version: number) => Promise<void>;
  handleDelete: () => Promise<void>;
}

export function AgentHeader({
  detail,
  onTry,
  testing,
  managing,
  handlePublish,
  handleDelete,
}: AgentHeaderProps) {
  const router = useRouter();
  const draft = detail.mine && detail.latest_version > detail.published_version;
  return (
    <div className="flex flex-wrap items-end justify-between gap-2">
      <div className="min-w-0">
        <ObjectHeader
          crumbs={[{ label: "Agents", onClick: () => router.push("/agents/") }, { label: detail.name }]}
          icon={Bot}
          title={detail.name}
        />
        <div className="mt-1 flex items-center gap-1.5 text-xs text-muted">
          {draft && <span>Draft v{detail.latest_version}</span>}
          {draft && detail.published_version > 0 && <span>·</span>}
          {detail.published_version > 0 && <span>Published v{detail.published_version}</span>}
          {!detail.mine && <Badge>Shared</Badge>}
        </div>
      </div>
      <div className="flex items-center gap-2">
        <Button aria-pressed={testing} onClick={onTry}>
          <Play />
          Try it
        </Button>
        {draft && !managing && (
          <Button variant="primary" onClick={() => void handlePublish(detail.latest_version)}>
            <Globe />
            Publish v{detail.latest_version}
          </Button>
        )}
        {detail.mine && !managing && (
          <Menu>
            <MenuTrigger asChild>
              <Button size="icon" aria-label="Agent actions">
                <Ellipsis />
              </Button>
            </MenuTrigger>
            <MenuContent align="end">
              {detail.published_version > 0 && (
                <MenuItem onSelect={() => void handlePublish(0)}>
                  <Globe />
                  Unpublish
                </MenuItem>
              )}
              <MenuItem tone="danger" onSelect={() => void handleDelete()}>
                <Trash2 />
                Delete agent
              </MenuItem>
            </MenuContent>
          </Menu>
        )}
      </div>
    </div>
  );
}
