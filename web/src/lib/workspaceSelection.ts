import type { SpaceView } from "./api";

export const WS_STORAGE_KEY = "agents.workspace";

export interface WorkspaceResolution {
  workspace: string | null;
  staleCleared: boolean;
}

/**
 * Pick the active workspace from a stored id and the server's workspace list.
 * If the stored id is not in `available`, it is considered stale (`staleCleared: true`)
 * and we fall back to the first available workspace, or `null` when the user has none.
 */
export function resolveWorkspaceSelection(
  stored: string | null | undefined,
  available: readonly Pick<SpaceView, "id">[],
): WorkspaceResolution {
  const id = stored?.trim() || "";
  if (available.length === 0) {
    return { workspace: null, staleCleared: Boolean(id && id !== "default") };
  }
  if (id && available.some((w) => w.id === id)) {
    return { workspace: id, staleCleared: false };
  }
  return { workspace: available[0].id, staleCleared: Boolean(id) };
}

export function clearStoredWorkspace(): void {
  try {
    localStorage.removeItem(WS_STORAGE_KEY);
  } catch {
    /* ignore */
  }
}

export function saveStoredWorkspace(ws: string): void {
  try {
    localStorage.setItem(WS_STORAGE_KEY, ws);
  } catch {
    /* ignore */
  }
}
