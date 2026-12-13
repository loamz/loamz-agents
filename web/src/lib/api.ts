import createClient from "openapi-fetch";
import type { components, paths } from "./api-types";

export type AgentView = components["schemas"]["AgentView"];
export type AgentDetail = components["schemas"]["AgentDetail"];
export type VersionView = components["schemas"]["VersionView"];
export type NewAgent = components["schemas"]["NewAgent"];
export type SessionView = components["schemas"]["SessionView"];
export type SessionDetail = components["schemas"]["SessionDetail"];
export type AskView = components["schemas"]["AskView"];
export type MessageView = components["schemas"]["MessageView"];
export type ToolView = components["schemas"]["ToolView"];
export type StreamEvent = components["schemas"]["StreamEvent"];
type Problem = components["schemas"]["Problem"];

export type MeInfo = components["schemas"]["Me"];
export type SpaceView = components["schemas"]["SpaceView"];
export type MemberView = components["schemas"]["MemberView"];
export type InvitationView = components["schemas"]["InvitationView"];

export type CollectionView = components["schemas"]["CollectionView"];
export type DocumentView = components["schemas"]["DocumentView"];
export type ImportJob = components["schemas"]["ImportView"];
export type PassageView = components["schemas"]["PassageView"];

export type Connection = components["schemas"]["Connection"];
export type ConnectionKind = components["schemas"]["ConnectionKind"];
export type ConnectionTool = components["schemas"]["ConnectionTool"];
export type ConnectionPart = components["schemas"]["ConnectionPart"];

export type WorkflowView = components["schemas"]["WorkflowView"];
export type WorkflowDetail = components["schemas"]["WorkflowDetail"];
export type WorkflowDefinition = components["schemas"]["WorkflowDefinition"];
export type Step = components["schemas"]["Step"];
export type RunView = components["schemas"]["RunView"];
export type StepView = components["schemas"]["StepView"];
export type ApprovalView = components["schemas"]["Approval"];
export type TriggerView = components["schemas"]["TriggerView"];
export type WorkflowToolAccess = components["schemas"]["WorkflowToolAccess"];

export type BudgetView = components["schemas"]["BudgetView"];
export type EntryView = components["schemas"]["EntryView"];
export type Verified = components["schemas"]["Verified"];
export type EraseReport = components["schemas"]["EraseReport"];

export const AGENTS_API_BASE = (import.meta.env.VITE_AGENTS_API ?? "").replace(/\/$/, "");

/** `token` may be a function, asked at each request, for a client that outlives one token. */
export function createAgentsClient(token: string | (() => string)) {
  const client = createClient<paths>({ baseUrl: AGENTS_API_BASE });
  client.use({
    onRequest({ request }) {
      request.headers.set("Authorization", `Bearer ${typeof token === "function" ? token() : token}`);
      return request;
    },
  });
  return client;
}

export type SkillSummary = components["schemas"]["SkillSummary"];
export type SkillDetail = components["schemas"]["SkillDetail"];

export type Listing = components["schemas"]["Listing"];
export type MarketKind = components["schemas"]["Kind"];
export type Permission = components["schemas"]["Permission"];
export type PermissionGroup = components["schemas"]["Group"];
export type PermissionChoice = components["schemas"]["Choice"];
export type Trust = components["schemas"]["Trust"];
export type Installed = components["schemas"]["Installed"];
export type Transcript = components["schemas"]["Transcript"];

/** The server writes its messages in lower case, as Rust errors are; on a screen they start a sentence. */
function asSentence(message: string): string {
  return message.charAt(0).toUpperCase() + message.slice(1);
}

export function formatProblem(error: unknown, fallback = "Request failed"): string {
  if (error && typeof error === "object") {
    const p = error as Partial<Problem>;
    if (typeof p.detail === "string" && p.detail) return asSentence(p.detail);
    if (typeof p.title === "string" && p.title) return asSentence(p.title);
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
