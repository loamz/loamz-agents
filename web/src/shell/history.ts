
/** Which page load made a history entry. The browser keeps entries across a reload, and one from before the reload
 * must not reopen a chat the new page never opened. */
export const VISIT = crypto.randomUUID();
export const chatOf = (state: unknown): string | null => {
  const s = state as { chat?: string; visit?: string } | null;
  return s?.visit === VISIT && s.chat ? s.chat : null;
};

export const profileOf = (state: unknown): boolean => {
  const s = state as { profile?: boolean; visit?: string } | null;
  return s?.visit === VISIT && s.profile === true;
};
export const tabOf = (state: unknown): "chats" | "agents" => {
  const s = state as { tab?: string; visit?: string } | null;
  return s?.visit === VISIT && s.tab === "agents" ? "agents" : "chats";
};

export const sectionOf = (state: unknown): string | null => {
  const s = state as { section?: string } | null;
  return profileOf(state) && typeof s?.section === "string" ? s.section : null;
};

/** An agent page has an address of its own (`/agents/new`, `/agents/<id>`, `/agents/<id>/info`, `/groups/<id>`), so it can be reloaded,
 * bookmarked and shared; this reads one. */
export const agentPathOf = (pathname: string): string | null =>
  /^\/(agents\/new|agents\/[\w-]+(\/info)?|groups\/[\w-]+)$/.test(pathname) ? pathname : null;

/** Writes the address with the browser's own history, past the agents console, whose patched one would put its `/chat` prefix on it. */
export function setAddress(mode: "push" | "replace", state: unknown, url: string): void {
  History.prototype[mode === "push" ? "pushState" : "replaceState"].call(window.history, state, "", url);
}

/** The agent whose conversation is open inside the Chats tab, if this entry says so. */
export const agentOf = (state: unknown): string | null => {
  const s = state as { agent?: string; visit?: string } | null;
  return s?.visit === VISIT && s.agent ? s.agent : null;
};
