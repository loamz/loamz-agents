// What the console is told at run time by the server that serves it (`/config.json`), so one build works under any address.
// Under `next dev` there is no such file and the development defaults stand.

export interface RuntimeConfig {
  authority: string;
  clientId: string;
  /** Origins that may frame the console and hand it a token. */
  frameOrigins: readonly string[];
}

const LOCAL_HOSTS = [
  "http://localhost:5175",
  "http://localhost:5180",
  "http://*.localhost:5175",
  "http://*.localhost:5180",
  "http://127.0.0.1:5175",
  "http://127.0.0.1:5180",
];

/** A production build with no `/config.json` is framed by nobody; the local origins are for development. */
export const DEFAULTS: RuntimeConfig = {
  authority: process.env.NEXT_PUBLIC_OIDC_AUTHORITY ?? "http://127.0.0.1:8082/realms/loamz",
  clientId: process.env.NEXT_PUBLIC_OIDC_CLIENT ?? "loamz-chat",
  frameOrigins: process.env.NODE_ENV === "production" ? [] : LOCAL_HOSTS,
};

export function readConfig(body: unknown): RuntimeConfig {
  const said = body as { authority?: unknown; client_id?: unknown; frame_origins?: unknown } | null;
  if (typeof said?.authority !== "string" || typeof said.client_id !== "string") return DEFAULTS;
  const frames = Array.isArray(said.frame_origins) ? said.frame_origins.filter((f): f is string => typeof f === "string") : [];
  return { authority: said.authority, clientId: said.client_id, frameOrigins: frames };
}

let loaded: Promise<RuntimeConfig> | null = null;

export function runtimeConfig(): Promise<RuntimeConfig> {
  loaded ??= fetch("/config.json")
    .then(async (r) => (r.ok ? readConfig(await r.json()) : DEFAULTS))
    .catch(() => DEFAULTS);
  return loaded;
}
