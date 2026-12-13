import { formatProblem, type createAgentsClient } from "@/src/lib/api";

type Client = ReturnType<typeof createAgentsClient>;
const sessions = "/api/v1/workspaces/{ws}/sessions";

export async function startTestChat(api: Client, ws: string, agentId: string, version: number) {
  const result = await api.POST(sessions, { params: { path: { ws } }, body: { agent_id: agentId, version } });
  if (!result.data) throw new Error(formatProblem(result.error, "Could not start a test chat"));
  return result.data.id;
}

export async function openTestChat(
  api: Client,
  ws: string,
  agentId: string,
  version: number,
  isCurrent: () => boolean,
) {
  const list = await api.GET(sessions, {
    params: { path: { ws }, query: { testing: true, agent_id: agentId } },
  });
  // Never create or retarget a chat on behalf of a view the user already left.
  if (!isCurrent()) return;
  if (!list.data) throw new Error(formatProblem(list.error, "Could not load test chats"));
  const newest = list.data.items[0];
  if (!newest) return startTestChat(api, ws, agentId, version);
  if (newest.version !== version) {
    const result = await api.PATCH("/api/v1/workspaces/{ws}/sessions/{id}", {
      params: { path: { ws, id: newest.id } },
      body: { version },
    });
    if (result.error) throw new Error(formatProblem(result.error, "Could not change the test version"));
  }
  return newest.id;
}
