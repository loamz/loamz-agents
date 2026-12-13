import { useCallback, useState } from "react";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { Database } from "lucide-react";
import { Checkbox } from "@/src/design";
import { type Connection, type ConnectionPart } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

/** What an agent may use of one connection, such as catalogs of Loamz Data. Of what is not ticked it sees nothing. */
export function ConnectionParts({
  connection,
  title,
  chosen,
  onChange,
}: {
  connection: Connection;
  title: string;
  chosen: string[];
  onChange: (chosen: string[]) => void;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [parts, setParts] = useState<ConnectionPart[] | null>(null);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/connections/{id}/parts", {
        params: { path: { ws: workspace, id: connection.id } },
      });
      if (isCurrent()) setParts(requireData(res, title + " does not answer").items);
    },
    [api, workspace, connection.id, title],
  );
  const { error, reload } = useWorkspaceLoad(!!api, read);
  const toggle = (id: string, ticked: boolean) =>
    onChange(ticked ? [...chosen, id] : chosen.filter((other) => other !== id));

  return (
    <section className="space-y-2">
      <div className="px-1">
        <div className="flex items-center gap-2">
          <Database className="text-muted" aria-hidden />
          <h2 className="text-sm font-semibold text-foreground">Data access ({title})</h2>
        </div>
        <p className="mt-0.5 text-xs text-muted">
          {chosen.length === 0 ? "Nothing ticked — this agent reads no data." : `${chosen.length} selected.`}
        </p>
      </div>
      {error ? (
        <LoadError message={error + " You can still save the agent."} retry={reload} />
      ) : parts === null ? (
        <Note>Loading…</Note>
      ) : parts.length === 0 ? (
        <Note>There is nothing in {title} that you can give to an agent.</Note>
      ) : (
        <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
          {parts.map((part) => (
            <div key={part.id} className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover">
              <Checkbox
                checked={chosen.includes(part.id)}
                onChange={(e) => toggle(part.id, e.target.checked)}
                label={
                  <div>
                    <div className="text-xs font-medium text-foreground">{part.name}</div>
                    <div className="font-mono text-2xs text-muted">{part.id}</div>
                  </div>
                }
              />
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

function Note({ children }: { children: React.ReactNode }) {
  return (
    <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">{children}</p>
  );
}
