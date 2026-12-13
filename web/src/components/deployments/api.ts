import { useMemo } from "react";
import { formatProblem, type createAgentsClient } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import type { components } from "@/src/lib/api-types";

type Schema = components["schemas"];
export type Deployment = Schema["Deployment"];
export type Access = Schema["DeploymentAccess"];
export type Proposal = Schema["AccessProposal"];
export type Usage = Schema["DeploymentUsage"];
export type Limits = Schema["DeploymentLimits"];
export type DeploymentApi = ReturnType<typeof deploymentApi>;

async function read<T>(response: Promise<{ data?: T; error?: unknown }>) {
  const { data, error } = await response;
  if (!data) throw new Error(formatProblem(error));
  return data;
}
async function remove(response: Promise<{ error?: unknown }>) {
  const { error } = await response;
  if (error) throw new Error(formatProblem(error));
}

function deploymentApi(api: ReturnType<typeof createAgentsClient>, ws: string) {
  const list = "/api/v1/workspaces/{ws}/deployments";
  const item = "/api/v1/workspaces/{ws}/deployments/{id}";
  const access = "/api/v1/workspaces/{ws}/deployments/{id}/access";
  const params = (id: string) => ({ path: { ws, id } });
  return {
    list: (agent_id: string) => read(api.GET(list, { params: { path: { ws }, query: { agent_id } } })),
    create: (agent_id: string, name: string) =>
      read(api.POST(list, { params: { path: { ws } }, body: { agent_id, name } })),
    get: (id: string) => read(api.GET(item, { params: params(id) })),
    update: (id: string, body: Schema["DeploymentChange"]) =>
      read(api.PATCH(item, { params: params(id), body })),
    remove: (id: string) => remove(api.DELETE(item, { params: params(id) })),
    erase: (id: string, user: string) =>
      read(
        api.DELETE("/api/v1/workspaces/{ws}/deployments/{id}/users/{user}", {
          params: { path: { ws, id, user } },
        }),
      ),
    proposal: (id: string, version: number) =>
      read(api.GET(access, { params: { ...params(id), query: { version } } })),
    approve: (id: string, body: Access) => read(api.PUT(access, { params: params(id), body })),
    withdraw: (id: string) => read(api.DELETE(access, { params: params(id) })),
    addKey: (id: string) =>
      read(api.POST("/api/v1/workspaces/{ws}/deployments/{id}/keys", { params: params(id) })),
    revoke: (id: string, key: string) =>
      remove(
        api.DELETE("/api/v1/workspaces/{ws}/deployments/{id}/keys/{key}", {
          params: { path: { ws, id, key } },
        }),
      ),
    limits: (id: string, body: Limits) =>
      read(api.PUT("/api/v1/workspaces/{ws}/deployments/{id}/limits", { params: params(id), body })),
    usage: (id: string, days: number) =>
      read(
        api.GET("/api/v1/workspaces/{ws}/deployments/{id}/usage", {
          params: { ...params(id), query: { days } },
        }),
      ),
  };
}

export function useDeploymentApi() {
  const client = useAgentsApi();
  const { workspace } = useAuth();
  return useMemo(() => (client && workspace ? deploymentApi(client, workspace) : null), [client, workspace]);
}
