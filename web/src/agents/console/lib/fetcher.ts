import { authed } from "../../../api";

/** The console was written for a server of its own that forwards `/chat/api/backend/*` to the agents API. Here the browser talks to the
 * agents API directly through this site's address with the signed-in person's token, so those addresses are mapped once, here. */
const MAP: [RegExp, string][] = [
  [/^\/chat\/api\/backend\//, "/agents-api/api/v1/"],
  [/^\/chat\/api\/chat\/respond\//, "/agents-api/api/v1/chat/respond/"],
  [/^\/chat\/api\/chat\/cancel/, "/agents-api/api/v1/chat/cancel"],
  [/^\/chat\/api\/chat(?=$|\?)/, "/agents-api/api/v1/chat"],
];
export function consoleFetch(input: string | URL | Request, init?: RequestInit): Promise<Response> {
  const url = typeof input === "string" ? input : input instanceof URL ? input.pathname + input.search : input.url;
  for (const [from, to] of MAP) if (from.test(url)) return authed(url.replace(from, to), init);
  if (url.startsWith("/agents-api/")) return authed(url, init);
  return consoleFetch(input, init);
}
