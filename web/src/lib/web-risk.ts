import { isConnectionTool } from "./connections";

// An agent that reaches the web and also reads private material can be talked, by a page or a document it reads, into sending
// that material out in a web address. The person building it is told; the choice is theirs.

const WEB = ["web_fetch", "web_search"];
const PRIVATE = ["search_knowledge", "run_python"];

/** `connections` are the parts of connections that the agent is given, such as catalogs. */
export function webAndPrivate(
  tools: readonly string[],
  knowledge: readonly string[],
  connections: Readonly<Record<string, readonly string[]>>,
): boolean {
  if (!tools.some((t) => WEB.includes(t))) return false;
  const givenParts = Object.values(connections).some((parts) => parts.length > 0);
  return knowledge.length > 0 || givenParts || tools.some((t) => PRIVATE.includes(t) || isConnectionTool(t));
}
