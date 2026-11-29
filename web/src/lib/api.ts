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

export type MeInfo = components["schemas"]["Me"];
export type SpaceView = components["schemas"]["SpaceView"];
export type MemberView = components["schemas"]["MemberView"];

export type CollectionView = components["schemas"]["CollectionView"];
export type DocumentView = components["schemas"]["DocumentView"];
export type Imported = components["schemas"]["Imported"];
export type PassageView = components["schemas"]["PassageView"];

export type McpConnection = components["schemas"]["McpConnection"];
export type McpTool = components["schemas"]["McpTool"];

export type WorkflowView = components["schemas"]["WorkflowView"];
export type WorkflowDetail = components["schemas"]["WorkflowDetail"];
export type WorkflowDefinition = components["schemas"]["WorkflowDefinition"];
export type Step = components["schemas"]["Step"];
export type RunView = components["schemas"]["RunView"];
export type StepView = components["schemas"]["StepView"];
export type WaitingView = components["schemas"]["WaitingView"];
export type DataAccessView = components["schemas"]["DataAccessView"];
export type PinnedAgent = components["schemas"]["PinnedAgent"];

export type BudgetView = components["schemas"]["BudgetView"];
export type EntryView = components["schemas"]["EntryView"];
export type EntryList = components["schemas"]["EntryList"];
export type Verified = components["schemas"]["Verified"];
export type IdentityView = components["schemas"]["IdentityView"];
export type EraseReport = components["schemas"]["EraseReport"];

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

export interface DataSecurable {
  id: string;
  name: string;
  kind?: string;
}

/** Catalogs of Loamz Data the caller can see in `ws`. */
export async function fetchDataCatalogs(ws: string, token: string): Promise<DataSecurable[]> {
  const r = await fetch(`${DATA_API_BASE}/api/v1/workspaces/${encodeURIComponent(ws)}/securables?parent_id=`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!r.ok) {
    throw new Error(`Could not load catalogs (${r.status})`);
  }
  const body = (await r.json()) as { items?: DataSecurable[] };
  return (body.items ?? []).filter((item) => !item.kind || item.kind === "catalog");
}

/** Children of a Loamz Data securable (catalog -> schema -> volume). */
export async function fetchDataChildren(ws: string, parentId: string, token: string): Promise<DataSecurable[]> {
  const r = await fetch(
    `${DATA_API_BASE}/api/v1/workspaces/${encodeURIComponent(ws)}/securables?parent_id=${encodeURIComponent(parentId)}`,
    { headers: { Authorization: `Bearer ${token}` } },
  );
  if (!r.ok) {
    throw new Error(`Could not load Data items (${r.status})`);
  }
  const body = (await r.json()) as { items?: DataSecurable[] };
  return body.items ?? [];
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

export function formatTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
