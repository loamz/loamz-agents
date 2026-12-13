import { useCallback, useEffect, useState } from "react";
import { formatProblem, type Connection, type ConnectionKind } from "./api";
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
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(
    async (stillShown: () => boolean = () => true) => {
      if (!api) return;
      try {
        const [kindsRes, connectionsRes] = await Promise.all([
          api.GET("/api/v1/connection-kinds"),
          api.GET("/api/v1/workspaces/{ws}/connections", { params: { path: { ws: workspace } } }),
        ]);
        if (!stillShown()) return;
        if (kindsRes.data) setKinds(kindsRes.data.items);
        if (connectionsRes.data) setConnections(connectionsRes.data.items);
        const refused = kindsRes.error ?? connectionsRes.error;
        setError(refused ? formatProblem(refused, "Could not load the connections") : null);
      } finally {
        if (stillShown()) setLoading(false);
      }
    },
    [api, workspace],
  );

  useEffect(() => {
    let shown = true;
    void (async () => {
      await reload(() => shown);
    })();
    return () => {
      shown = false;
    };
  }, [reload]);

  return { kinds, connections, loading, error, reload };
}
