import { Link, useRouter } from "@/src/lib/router";
import { ArrowLeft, Bot, Globe, Trash2 } from "lucide-react";
import { Badge, Button, ObjectHeader } from "@/src/design";
import { type AgentDetail } from "@/src/lib/api";

interface AgentHeaderProps {
  detail: AgentDetail;
  handlePublish: (version: number) => Promise<void>;
  handleDelete: () => Promise<void>;
}
export function AgentHeader({ detail, handlePublish, handleDelete }: AgentHeaderProps) {
  const router = useRouter();
  return (
    <ObjectHeader
      crumbs={[{ label: "Agents", onClick: () => router.push("/agents/") }, { label: detail.name }]}
      icon={Bot}
      title={detail.name}
      tools={
        <div className="flex items-center gap-1.5">
          {detail.published_version > 0 ? (
            <Badge tone="success">Published v{detail.published_version}</Badge>
          ) : (
            <Badge>Draft</Badge>
          )}
          {!detail.mine && <Badge>Shared</Badge>}
        </div>
      }
      actions={
        <div className="flex items-center gap-2">
          <Link href="/agents/">
            <Button size="sm" variant="secondary">
              <ArrowLeft />
              <span>Back</span>
            </Button>
          </Link>
          {detail.mine && (
            <>
              {detail.published_version > 0 && (
                <Button size="sm" variant="secondary" onClick={() => void handlePublish(0)}>
                  Unpublish
                </Button>
              )}
              {detail.latest_version > detail.published_version && (
                <Button size="sm" onClick={() => void handlePublish(detail.latest_version)}>
                  <Globe />
                  <span>Publish v{detail.latest_version}</span>
                </Button>
              )}
              <Button size="sm" variant="danger" onClick={() => void handleDelete()} aria-label="Delete agent">
                <Trash2 />
                <span>Delete</span>
              </Button>
            </>
          )}
        </div>
      }
    />
  );
}
