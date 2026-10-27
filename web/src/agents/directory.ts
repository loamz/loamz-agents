import type { Member } from "../people";

/** The directory will later come from the chat server. The override is for the local development realm. */
export const HELPER_EMAIL = import.meta.env.VITE_AGENT_EMAIL || "helper@agents.loamz.com";
export const AGENTS = [{ handle: "helper", name: "Helper", email: HELPER_EMAIL, description: "Summaries, translation and drafts" }] as const;
export type DirectoryAgent = (typeof AGENTS)[number];

/** Find a mention at the caret, only at the start of a word and only for certified agent members. */
export function mentionSuggestions(text: string, caret: number, members: Member[]) {
  const match = /(?:^|\s)@([a-z0-9_-]*)$/i.exec(text.slice(0, caret));
  if (!match) return null;
  const prefix = (match[1] ?? "").toLowerCase();
  const start = caret - prefix.length - 1;
  const matches = AGENTS.filter((agent) => agent.handle.startsWith(prefix) && members.some((member) => member.kind === "agent" && member.name.toLowerCase() === agent.name.toLowerCase()));
  const suffix = /^[a-z0-9_-]*/i.exec(text.slice(caret))?.[0] ?? "";
  return matches.length ? { start, end: caret + suffix.length, matches } : null;
}
