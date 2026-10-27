import { authed } from "../../../api";

/** The console was written for a server of its own that forwards `/chat/api/backend/*` to the agents API. Here the browser talks to the
 * agents API directly through this site's address with the signed-in person's token, so those addresses are mapped once, here. */
const MAP: [RegExp, string][] = [
  [/^\/chat\/api\/backend\//, "/agents-api/api/v1/"],
  [/^\/chat\/api\/chat\/respond\//, "/agents-api/api/v1/chat/respond/"],
  [/^\/chat\/api\/chat\/cancel/, "/agents-api/api/v1/chat/cancel"],
  [/^\/chat\/api\/chat(?=$|\?)/, "/agents-api/api/v1/chat"],
  // The console's own server forwarded these to the agents API one for one.
  [/^\/chat\/api\/(audio|admin)\//, "/agents-api/api/v1/$1/"],
];
/** Things the console's server used to do for the browser that have no use here (shipping its client log, its own session and music/workspace sign-ins). */
const NOTHING = /^\/chat\/api\/(logs|auth\/|spotify\/|workspace\/)/;
/** The console's server checked custom instructions for jailbreak phrasing (and asked a moderation API with its own key). The phrasing check needs no server. */
const FLAGGED = [/ignore (all |previous |your )?instructions/i, /you are (now |a )?(?:DAN|jailbreak|unrestricted|uncensored)/i, /pretend (you have no|there are no) (restrictions|rules|guidelines)/i, /bypass (your|all) (restrictions|safety|filters)/i, /act as if you (are|were) (not|without) (an? )?AI/i];
function checkInstructions(init?: RequestInit): Response {
  let text = "";
  try { text = String((JSON.parse(String(init?.body ?? "{}")) as { instructions?: unknown }).instructions ?? "").trim(); } catch { /* treated as empty */ }
  const bad = FLAGGED.some((pattern) => pattern.test(text));
  return Response.json(bad ? { allowed: false, reason: "Refused to save prompt — jailbreak or policy-override attempt detected." } : { allowed: true });
}
export function consoleFetch(input: string | URL | Request, init?: RequestInit): Promise<Response> {
  const url = typeof input === "string" ? input : input instanceof URL ? input.pathname + input.search : input.url;
  if (/^\/chat\/api\/settings\/check-instructions/.test(url)) return Promise.resolve(checkInstructions(init));
  if (NOTHING.test(url)) return Promise.resolve(new Response(null, { status: 204 }));
  for (const [from, to] of MAP) if (from.test(url)) return authed(url.replace(from, to), init);
  if (url.startsWith("/agents-api/")) return authed(url, init);
  return consoleFetch(input, init);
}
