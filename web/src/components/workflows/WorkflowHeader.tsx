import { Globe, MoreHorizontal, Play, Trash2, Waypoints } from "lucide-react";
import { Badge, Button, Menu, MenuContent, MenuItem, MenuTrigger, ObjectHeader } from "@/src/design";
import { type WorkflowDetail } from "@/src/lib/api";

interface HeaderProps {
  detail: WorkflowDetail;
  back: () => void;
  onRun: () => void;
  handlePublish: (version: number) => Promise<void>;
  handleDelete: () => Promise<void>;
}
export function WorkflowHeader({ detail, back, onRun, handlePublish, handleDelete }: HeaderProps) {
  return (
    <ObjectHeader
      crumbs={[{ label: "Workflows", onClick: back }]}
      icon={Waypoints}
      title={detail.name}
      tools={
        detail.published_version > 0 ? (
          <Badge tone="success">Published v{detail.published_version}</Badge>
        ) : (
          <Badge>Draft</Badge>
        )
      }
      actions={
        <>
          {(detail.published_version > 0 || detail.mine) && (
            <Button size="md" variant="primary" onClick={onRun}>
              <Play />
              <span>Run</span>
            </Button>
          )}
          {detail.mine && detail.latest_version > detail.published_version && (
            <Button size="md" variant="secondary" onClick={() => void handlePublish(detail.latest_version)}>
              <Globe />
              <span>Publish v{detail.latest_version}</span>
            </Button>
          )}
          {detail.mine && (
            <Menu>
              <MenuTrigger asChild>
                <Button variant="ghost" size="icon" aria-label="More">
                  <MoreHorizontal />
                </Button>
              </MenuTrigger>
              <MenuContent align="end">
                {detail.published_version > 0 && (
                  <MenuItem onSelect={() => void handlePublish(0)}>Unpublish</MenuItem>
                )}
                <MenuItem onSelect={() => void handleDelete()}>
                  <Trash2 className="mr-2 size-4 text-danger" />
                  <span className="text-danger">Delete</span>
                </MenuItem>
              </MenuContent>
            </Menu>
          )}
        </>
      }
    />
  );
}
