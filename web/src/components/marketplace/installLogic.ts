import type { Listing, MarketKind, Permission, PermissionChoice, PermissionGroup } from "@/src/lib/api";

export type MarketTab = "skills" | "tools" | "connectors" | "plugins" | "agents";
export type PermissionMap = Record<string, PermissionChoice>;

function fallbackChoice(group: PermissionGroup): PermissionChoice {
  return group === "write" || group === "delete" ? "ask" : "allow";
}

/** Starting permission choices for a listing: each group's default, or `ask` for write/delete when unspecified. */
export function defaultPermissions(item: Pick<Listing, "permissions">): PermissionMap {
  return Object.fromEntries(
    item.permissions.map((p: Permission) => [p.group, p.default ?? fallbackChoice(p.group)]),
  );
}

/** Whether a listing can be added in one tap without opening the consent dialog. */
export function isSimpleInstall(item: Pick<Listing, "kind" | "permissions" | "needs">): boolean {
  if (item.needs) return false;
  if (item.kind === "connector") return false;
  return item.permissions.every((p) => p.group === "read");
}

/** Whether every permission group on the listing is currently set to `block`. */
export function isBlockedAll(item: Pick<Listing, "permissions">, permissions: PermissionMap): boolean {
  return (
    item.permissions.length > 0 &&
    item.permissions.every((p) => (permissions[p.group] ?? p.default ?? fallbackChoice(p.group)) === "block")
  );
}

/** Return a new permission map with one group's choice updated. */
export function mergePermissionChange(
  current: PermissionMap,
  group: PermissionGroup,
  choice: PermissionChoice,
): PermissionMap {
  return { ...current, [group]: choice };
}

/** Whether a listing belongs to the given Marketplace tab. */
export function inMarketTab(item: { kind: MarketKind }, tab: MarketTab): boolean {
  if (tab === "skills") return item.kind === "skill";
  if (tab === "tools") return item.kind === "tool";
  if (tab === "connectors") return item.kind === "connector";
  if (tab === "plugins") return item.kind === "plugin";
  return item.kind === "agent";
}
