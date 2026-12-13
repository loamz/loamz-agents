import { useRouter } from "@/src/lib/router";
import { MessageSquare, Pencil, Trash2 } from "lucide-react";
import { Badge, Button } from "@/src/design";
import { type AgentView } from "@/src/lib/api";
import { formatTime } from "./agentTime";

interface AgentCardProps {
  agent: AgentView;
  open: (agent: AgentView) => Promise<void>;
  remove: (agent: AgentView) => Promise<void>;
}
export function AgentCard({ agent, open, remove }: AgentCardProps) {
  const router = useRouter();
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4">
      <div className="flex items-start gap-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-badge text-sm font-semibold text-foreground">
          {agent.name.trim().charAt(0).toUpperCase() || "A"}
        </span>
        <div className="min-w-0">
          <h2 className="truncate text-sm font-semibold text-foreground">{agent.name}</h2>
          <p className="line-clamp-2 min-h-8 text-xs leading-4 text-muted">
            {agent.summary || "No instructions yet."}
          </p>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 text-2xs text-muted">
        {agent.published_version > 0 ? (
          <Badge tone="success">Published v{agent.published_version}</Badge>
        ) : (
          <Badge>Draft</Badge>
        )}
        {!agent.mine && <Badge>Shared</Badge>}
        <span>v{agent.latest_version}</span>
        <span aria-hidden>·</span>
        <span>{formatTime(agent.updated_ms)}</span>
      </div>
      <div className="mt-auto flex items-center justify-between border-t border-border pt-3">
        <Button size="sm" variant="secondary" onClick={() => void open(agent)}>
          <MessageSquare />
          <span>Open</span>
        </Button>
        <div className="flex items-center gap-1">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => router.push(`/agents/?id=${encodeURIComponent(agent.id)}`)}
          >
            <Pencil />
            <span>{agent.mine ? "Edit" : "View"}</span>
          </Button>
          {agent.mine && (
            <Button size="sm" variant="ghost" className="text-danger" onClick={() => void remove(agent)}>
              <Trash2 />
              <span>Delete</span>
            </Button>
          )}
        </div>
      </div>
    </li>
  );
}
