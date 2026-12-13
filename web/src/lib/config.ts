// What the console is told at run time by the server that serves it (`/config.json`), so one build works under any address.
// Under the development server there is no such file and the development defaults stand.

interface RuntimeConfig {
  authority: string;
  clientId: string;
  /** Origins that may frame the console and hand it a token. */
  frameOrigins: readonly string[];
  /** Sign-in providers, such as `google`, that get a button of their own. */
  signInProviders: readonly string[];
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
  authority: import.meta.env.VITE_OIDC_AUTHORITY ?? "http://127.0.0.1:8082/realms/loamz",
  clientId: import.meta.env.VITE_OIDC_CLIENT ?? "loamz-chat",
  frameOrigins: import.meta.env.PROD ? [] : LOCAL_HOSTS,
  signInProviders: [],
};

const PROVIDER = /^[a-z0-9_-]{1,64}$/;

const strings = (said: unknown): string[] => (Array.isArray(said) ? said.filter((s): s is string => typeof s === "string") : []);

export function readConfig(body: unknown): RuntimeConfig {
  const said = body as {
    authority?: unknown;
    client_id?: unknown;
    frame_origins?: unknown;
    sign_in_providers?: unknown;
  } | null;
  if (typeof said?.authority !== "string" || typeof said.client_id !== "string") return DEFAULTS;
  return {
    authority: said.authority,
    clientId: said.client_id,
    frameOrigins: strings(said.frame_origins),
    signInProviders: strings(said.sign_in_providers).filter((name) => PROVIDER.test(name)),
  };
}

let loaded: Promise<RuntimeConfig> | null = null;

export function runtimeConfig(): Promise<RuntimeConfig> {
  loaded ??= fetch("/config.json")
    .then(async (r) => (r.ok ? readConfig(await r.json()) : DEFAULTS))
    .catch(() => DEFAULTS);
  return loaded;
}
