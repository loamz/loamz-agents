// An agent that reaches the web and also reads private material can be talked, by a page or a document it reads, into sending
// that material out in a web address. The person building it is told; the choice is theirs.

const WEB = ["web_fetch", "web_search"];
const PRIVATE = ["search_knowledge", "run_python", "list_tables", "describe_table", "query"];

export function webAndPrivate(tools: readonly string[], knowledge: readonly string[], catalogs: readonly string[]): boolean {
  if (!tools.some((t) => WEB.includes(t))) return false;
  return knowledge.length > 0 || catalogs.length > 0 || tools.some((t) => PRIVATE.includes(t) || t.startsWith("mcp."));
}
