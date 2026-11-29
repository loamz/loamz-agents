import createClient from "openapi-fetch";
import type { components, paths } from "./api-types";

export type AgentView = components["schemas"]["AgentView"];
export type AgentDetail = components["schemas"]["AgentDetail"];
export type VersionView = components["schemas"]["VersionView"];
export type NewAgent = components["schemas"]["NewAgent"];
export type NewVersion = components["schemas"]["NewVersion"];
export type ThreadView = components["schemas"]["ThreadView"];
export type ThreadDetail = components["schemas"]["ThreadDetail"];
export type MessageView = components["schemas"]["MessageView"];
export type ToolCallView = components["schemas"]["ToolCallView"];
export type ToolView = components["schemas"]["ToolView"];
export type StreamEvent = components["schemas"]["StreamEvent"];
export type Problem = components["schemas"]["Problem"];

export const AGENTS_API_BASE = (process.env.NEXT_PUBLIC_AGENTS_API ?? "").replace(/\/$/, "");
export const DATA_API_BASE = (process.env.NEXT_PUBLIC_DATA_API ?? "/data-api").replace(/\/$/, "");

export function createAgentsClient(token: string) {
  return createClient<paths>({
    baseUrl: AGENTS_API_BASE,
    headers: {
      Authorization: `Bearer ${token}`,
    },
  });
}

export interface DataCatalog {
  id: string;
  name: string;
  kind?: string;
}

/** Catalogs of Loamz Data the caller can see in `ws`. */
export async function fetchDataCatalogs(ws: string, token: string): Promise<DataCatalog[]> {
  const r = await fetch(`${DATA_API_BASE}/api/v1/workspaces/${encodeURIComponent(ws)}/securables?parent_id=`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!r.ok) {
    throw new Error(`Could not load catalogs (${r.status})`);
  }
  const body = (await r.json()) as { items?: DataCatalog[] };
  return (body.items ?? []).filter((item) => !item.kind || item.kind === "catalog");
}

export function formatProblem(error: unknown, fallback = "Request failed"): string {
  if (error && typeof error === "object") {
    const p = error as Partial<Problem>;
    if (typeof p.detail === "string" && p.detail) return p.detail;
    if (typeof p.title === "string" && p.title) return p.title;
  }
  if (error instanceof Error) return error.message;
  return fallback;
}
