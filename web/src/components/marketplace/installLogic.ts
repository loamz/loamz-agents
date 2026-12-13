import type { Connection, Listing, MarketKind, Permission, PermissionChoice, PermissionGroup } from "@/src/lib/api";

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

/** Whether the catalog item can be used here. A connector without an address needs an account sign-in this server does not have. */
export function isOffered(item: Pick<Listing, "kind" | "mcp_url">): boolean {
  return item.kind !== "connector" || Boolean(item.mcp_url);
}

const sameAddress = (a: string, b: string) => URL.canParse(a) && URL.canParse(b) && new URL(a).href === new URL(b).href;

/** Whether the workspace already reaches the service. Its address is shown only to who may change it, so its name counts too. */
export function isConnected(
  item: Pick<Listing, "id" | "mcp_url">,
  connections: Pick<Connection, "name" | "address">[],
): boolean {
  return connections.some(
    (c) => c.name === item.id || (!!c.address && !!item.mcp_url && sameAddress(c.address, item.mcp_url)),
  );
}
