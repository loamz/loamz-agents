import type { createAgentsClient, SpaceView } from "./api";

const STORAGE_KEY = "agents.workspace";

/** The workspace chosen before: named in the address of the page, else the one last used here. */
export function rememberedWorkspace(): string {
  const named = new URLSearchParams(window.location.search).get("ws");
  if (named) {
    rememberWorkspace(named);
    return named;
  }
  try {
    return localStorage.getItem(STORAGE_KEY) ?? "";
  } catch {
    return ""; // The browser keeps nothing for this page
  }
}

export function rememberWorkspace(id: string): void {
  try {
    localStorage.setItem(STORAGE_KEY, id);
  } catch {
    /* The browser keeps nothing for this page */
  }
}

/** The workspace to show: the chosen one, else the first. `null` when the person has none. */
export function pickWorkspace(chosen: string, mine: readonly Pick<SpaceView, "id">[]): string | null {
  const stillThere = mine.some((w) => w.id === chosen);
  return stillThere ? chosen : (mine[0]?.id ?? null);
}

/**
 * The workspace that the page around this one means. Loamz Chat names one of ours; Loamz Data names its own, and ours
 * is the one connected to it. `null` when the person has no such workspace.
 */
export async function workspaceMeantByHost(
  api: ReturnType<typeof createAgentsClient>,
  named: string,
  mine: readonly Pick<SpaceView, "id">[],
): Promise<string | null> {
  if (mine.some((w) => w.id === named)) return named;
  const connected = await api.GET("/api/v1/workspaces", {
    params: { query: { connected_kind: "loamz-data", connected_address: named } },
  });
  return connected.data?.items[0]?.id ?? null;
}
