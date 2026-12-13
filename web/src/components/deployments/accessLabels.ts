import { type createAgentsClient, formatProblem } from "@/src/lib/api";
import { toolPrefix } from "@/src/lib/connections";
import type { Proposal } from "./api";

type Client = ReturnType<typeof createAgentsClient>;

// The IDs in the proposal are authoritative. Names only help the reviewer identify them.
export async function accessLabels(api: Client, ws: string, proposal: Proposal) {
  const labels = new Map<string, string>();
  const params = { path: { ws } };
  if (proposal.knowledge.length) {
    const result = await api.GET("/api/v1/workspaces/{ws}/collections", { params });
    if (!result.data) throw new Error(formatProblem(result.error, "Could not resolve collection names"));
    for (const item of result.data) labels.set("knowledge/" + item.id, item.name);
  }
  if (!Object.keys(proposal.connections).length) return labels;
  const [kinds, connections] = await Promise.all([
    api.GET("/api/v1/connection-kinds"),
    api.GET("/api/v1/workspaces/{ws}/connections", { params }),
  ]);
  if (!kinds.data || !connections.data)
    throw new Error(formatProblem(kinds.error ?? connections.error, "Could not resolve connection names"));
  for (const connection of connections.data.items) {
    const kind = kinds.data.items.find((item) => item.kind === connection.kind);
    if (!kind?.has_parts) continue;
    const prefix = toolPrefix(kind, connection);
    if (!proposal.connections[prefix]?.length) continue;
    const result = await api.GET("/api/v1/workspaces/{ws}/connections/{id}/parts", {
      params: { path: { ws, id: connection.id } },
    });
    if (!result.data) throw new Error(formatProblem(result.error, "Could not resolve data names"));
    for (const item of result.data.items) labels.set(prefix + "/" + item.id, item.name);
  }
  return labels;
}
