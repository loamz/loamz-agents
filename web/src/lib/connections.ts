import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useState } from "react";
import { type Connection, type ConnectionKind } from "./api";
import { useAgentsApi, useAuth } from "./auth";

/** What stands in front of the names of a connection's tools, and what an agent's parts of it are saved under. */
export function toolPrefix(kind: ConnectionKind, connection: Connection): string {
  return kind.one_per_workspace ? kind.kind : `${kind.kind}.${connection.name}`;
}

/** Whether a tool is a connection's: this server's own have no dot in their names. */
export function isConnectionTool(tool: string): boolean {
  return tool.includes(".");
}

export interface WorkspaceConnections {
  kinds: ConnectionKind[];
  connections: Connection[];
  loading: boolean;
  error: string | null;
  reload: () => Promise<void>;
}

/** The connections of the workspace on the screen, and the kinds that can be added here. */
export function useConnections(): WorkspaceConnections {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [kinds, setKinds] = useState<ConnectionKind[]>([]);
  const [connections, setConnections] = useState<Connection[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [kindsRes, connectionsRes] = await Promise.all([
        api.GET("/api/v1/connection-kinds"),
        api.GET("/api/v1/workspaces/{ws}/connections", { params: { path: { ws: workspace } } }),
      ]);

      if (!isCurrent()) return;
      const kinds = requireData(kindsRes, "Could not load connection types");
      const connections = requireData(connectionsRes, "Could not load connections");
      setKinds(kinds.items);
      setConnections(connections.items);
    },
    [api, workspace],
  );
  const { loading, error, reload } = useWorkspaceLoad(!!api, read);
  return { kinds, connections, loading, error, reload };
}
