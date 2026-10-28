export type Kind = "Skill" | "Tool" | "Connector" | "Agent" | "Plugin";
export type Choice = "allow" | "ask" | "block";
export type Group = "read" | "write" | "delete";
export type Permission = { group: Group; label: string; default: Choice };
export type Listing = {
  id: string; kind: Kind; name: string; tagline: string; description: string; icon: string;
  category: string; publisher: string; trust: "verified" | "publisher" | "community"; publisherUrl?: string; checkedOn?: string; tools?: string[]; permissions: Permission[];
  needs?: string; configured?: boolean; mcpUrl?: string; includes?: string[]; provides?: string[]; wants?: string[]; agentName?: string; role?: string; instructions?: string; dataSeenBy: string[]; version: string; addedAt: string; installs: number; trending: number;
};
export type Permissions = Record<string, Choice>;
export type Install = { id: string; enabled: boolean; permissions: Permissions; connection?: "connected" | "attention" };
/** One of the person's own skills (a SKILL.md): its name and description are always known to the assistant, its instructions load when it uses it. */
export type Skill = { id: string; name: string; description: string; instructions: string; enabled: boolean };
export type SkillDraft = { name: string; description: string; instructions: string };
export type ScanFinding = { file: string; problem: string };
/** A connector the person adds by the address of its MCP server. A token is only for servers that use one instead of a sign-in. */
export type CustomDraft = { name: string; url: string; token?: string };
export const isCustom = (item: Pick<Listing, "id">) => item.id.startsWith("custom-");
export type UploadResult = { created: Skill[]; findings: ScanFinding[] };
/** One tool a connected connector offers, for choosing which an agent may use. `readHint` is only the server's own word, used to tick reads at first. */
export type ConnectorTool = { name: string; description: string; group: Group; readHint: boolean };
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
  /** What a connected connector offers. Absent in the demo. */
  connectorTools?(id: string): Promise<ConnectorTool[]>;
  /** Connectors the person adds by address. Absent in the demo. */
  custom?: { add(draft: CustomDraft): Promise<Listing> };
  /** The person's own skills. Absent in the demo. */
  skills?: {
    list(): Promise<Skill[]>;
    create(draft: SkillDraft): Promise<Skill>;
    upload(file: File): Promise<UploadResult>;
    update(id: string, change: Partial<SkillDraft> & { enabled?: boolean }): Promise<Skill>;
    remove(id: string): Promise<void>;
  };
}
