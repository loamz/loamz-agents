import { useCallback, useState } from "react";
import { type ConnectionDraft } from "@/src/components/connections/AddConnectionDialog";
import { type Listing } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";
import { useConnections } from "@/src/lib/connections";
import { isConnected } from "./installLogic";

/** The kind of connection that a vendor's own tool server is reached by. */
const TOOL_SERVER = "mcp";

/** The connectors of the workspace, and adding one: a service from the catalog, or one the person names. */
export function useConnect() {
  const { isWorkspaceAdmin } = useAuth();
  const connected = useConnections();
  const { kinds, connections } = connected;
  const [adding, setAdding] = useState<{ draft?: ConnectionDraft } | null>(null);

  const addableKinds = kinds.filter((k) => {
    const mayAdd = isWorkspaceAdmin || !k.only_admins_add;
    const isTaken = k.one_per_workspace && connections.some((c) => c.kind === k.kind);
    return mayAdd && !isTaken;
  });
  const connect = (item: Listing) =>
    setAdding({ draft: { title: item.name, kind: TOOL_SERVER, name: item.id, address: item.mcp_url ?? "" } });
  const has = useCallback((item: Listing) => isConnected(item, connections), [connections]);

  return { connected, addableKinds, adding, connect, addOther: () => setAdding({}), close: () => setAdding(null), has };
}
export type Connect = ReturnType<typeof useConnect>;
