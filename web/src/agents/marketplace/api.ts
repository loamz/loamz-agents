export type Kind = "Skill" | "Tool" | "Connector" | "Agent";
export type Choice = "allow" | "ask" | "block";
export type Group = "read" | "write" | "delete";
export type Permission = { group: Group; label: string; default: Choice };
export type Listing = {
  id: string; kind: Kind; name: string; tagline: string; description: string; icon: string;
  category: string; publisher: string; trust: "verified" | "publisher" | "community"; publisherUrl?: string; checkedOn?: string; tools?: string[]; permissions: Permission[];
  needs?: string; configured?: boolean; dataSeenBy: string[]; version: string; addedAt: string; installs: number; trending: number;
};
export type Permissions = Record<string, Choice>;
export type Install = { id: string; enabled: boolean; permissions: Permissions; connection?: "connected" | "attention" };
export type Query = { text?: string; kind?: Kind | "All"; category?: string; sort?: "Recommended" | "Most popular" | "Trending" | "Newest" | "A to Z" };
export interface MarketplaceApi {
  list(query: Query): Promise<Listing[]>;
  get(id: string): Promise<Listing | undefined>;
  installs(): Promise<Install[]>;
  install(id: string, permissions: Permissions): Promise<void>;
  setEnabled(id: string, on: boolean): Promise<void>;
  setPermissions(id: string, permissions: Permissions): Promise<void>;
  remove(id: string): Promise<void>;
  /** Where to send the person to sign in on the vendor's own page. Absent for items that need no sign-in. */
  connect?(id: string): Promise<string>;
}
