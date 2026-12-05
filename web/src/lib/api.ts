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
export type ImportJob = components["schemas"]["ImportView"];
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

export function createAgentsClient(token: string) {
  return createClient<paths>({
    baseUrl: AGENTS_API_BASE,
    headers: {
      Authorization: `Bearer ${token}`,
    },
  });
}

export type CatalogView = components["schemas"]["CatalogView"];
export type SkillSummary = components["schemas"]["SkillSummary"];
export type SkillDetail = components["schemas"]["SkillDetail"];

export type MarketCatalog = components["schemas"]["Catalog"];
export type Listing = components["schemas"]["Listing"];
export type MarketKind = components["schemas"]["Kind"];
export type Permission = components["schemas"]["Permission"];
export type PermissionGroup = components["schemas"]["Group"];
export type PermissionChoice = components["schemas"]["Choice"];
export type Trust = components["schemas"]["Trust"];
export type Installed = components["schemas"]["Installed"];
export type NewInstall = components["schemas"]["NewInstall"];
export type InstallChange = components["schemas"]["InstallChange"];
export type SpeakRequest = components["schemas"]["Speak"];
export type Transcript = components["schemas"]["Transcript"];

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
