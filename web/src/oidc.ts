/** Sign-in for everyone through Keycloak: Google for people, the company's own sign-in for organizations, by authorization code
 * with PKCE. This page never sees a password. The token is kept in memory only. */

const AUTHORITY = import.meta.env.VITE_OIDC_AUTHORITY ?? "http://127.0.0.1:8082/realms/loamz";
const CLIENT_ID: string = import.meta.env.VITE_OIDC_CLIENT ?? "loamz-chat";
const KEY = "chat.oidc";
/** Set once someone has signed in here, so a reload can go straight back through Keycloak's own session. */
const SEEN = "chat.signed-in";

export const CALLBACK = "/auth/callback";

function b64url(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

function random(bytes: number): string {
  return b64url(crypto.getRandomValues(new Uint8Array(bytes)));
}

/** S256: the base64url of the SHA-256 of the verifier (RFC 7636). */
export async function challengeFor(verifier: string): Promise<string> {
  return b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
}

export async function authorizeUrl(origin: string, email: string, verifier: string, state: string, idp = "", action = "", silent = false): Promise<string> {
  const q = new URLSearchParams({
    client_id: CLIENT_ID,
    response_type: "code",
    scope: "openid profile email",
    redirect_uri: origin + CALLBACK,
    state,
    code_challenge: await challengeFor(verifier),
    code_challenge_method: "S256",
  });
  if (email) q.set("login_hint", email);
  // Naming the identity provider skips Keycloak's own page and goes straight to Google.
  if (idp) q.set("kc_idp_hint", idp);
  // Keycloak asks for one extra step before returning, such as confirming that the account is to be deleted.
  if (action) q.set("kc_action", action);
  // Only to pick up a sign-in Keycloak already has: if it has none it comes straight back with an error, and shows no page of its own.
  if (silent) q.set("prompt", "none");
  return `${AUTHORITY}/protocol/openid-connect/auth?${q}`;
}

/** Sends the person to Keycloak: straight to Google (`idp: "google"`), or to the company sign-in page with the
 * email address as a hint. */
export async function beginSignIn(email = "", idp = "", action = "", silent = false): Promise<void> {
  const verifier = random(48);
  const state = random(24);
  sessionStorage.setItem(KEY, JSON.stringify({ verifier, state }));
  window.location.assign(await authorizeUrl(window.location.origin, email.trim(), verifier, state, idp, action, silent));
}

/** Sends the person to Keycloak to confirm deleting their sign-in account. They come back signed out. */
export function beginAccountDeletion(): Promise<void> {
  try {
    localStorage.removeItem(SEEN); // the next visit starts at our own sign-in page, not at an account that no longer exists
  } catch {
    /* nothing to forget */
  }
  return beginSignIn("", "", "delete_account");
}

/** True if someone has signed in on this browser before. */
export const signedInBefore = (): boolean => {
  try {
    return localStorage.getItem(SEEN) === "1";
  } catch {
    return false;
  }
};

/** Leaves Keycloak too, so the next person does not get in as the last one. */
export function endSignIn(idToken: string | null = null): void {
  try {
    localStorage.removeItem(SEEN);
  } catch {
    /* nothing to forget */
  }
  const q = new URLSearchParams({ client_id: CLIENT_ID, post_logout_redirect_uri: window.location.origin + "/" });
  if (idToken) q.set("id_token_hint", idToken);
  window.location.assign(`${AUTHORITY}/protocol/openid-connect/logout?${q}`);
}

export interface Token {
  accessToken: string;
  expiresIn: number;
  refreshToken: string | null;
  /** Proves to Keycloak who is signing out, so it can skip its "do you want to log out?" page. */
  idToken: string | null;
}

async function tokens(form: Record<string, string>): Promise<Token> {
  const r = await fetch(`${AUTHORITY}/protocol/openid-connect/token`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ client_id: CLIENT_ID, ...form }),
  });
  if (!r.ok) throw new Error("Sign-in did not complete. Try again.");
  const body = (await r.json()) as { access_token: string; expires_in: number; refresh_token?: string; id_token?: string };
  return { accessToken: body.access_token, expiresIn: body.expires_in, refreshToken: body.refresh_token ?? null, idToken: body.id_token ?? null };
}

/** When the page was opened by the sign-in page redirecting back, finishes the sign-in. Returns null when
 * this is not such a visit. A reply with the wrong `state` is refused: it did not start from this tab. */
export async function finishSignIn(href: string): Promise<Token | null> {
  const url = new URL(href);
  if (url.pathname !== CALLBACK) return null;
  const saved = sessionStorage.getItem(KEY);
  sessionStorage.removeItem(KEY);
  const code = url.searchParams.get("code");
  // The quiet try found no sign-in at Keycloak (it ended, or this is a new device): forget the marker so our own sign-in page opens.
  if (["login_required", "interaction_required", "consent_required"].includes(url.searchParams.get("error") ?? "")) {
    try {
      localStorage.removeItem(SEEN);
    } catch {
      /* nothing to forget */
    }
    throw new Error("Signed out. Sign in again.");
  }
  if (url.searchParams.has("error") || !code || !saved) throw new Error("Sign-in did not complete. Try again.");
  const { verifier, state } = JSON.parse(saved) as { verifier: string; state: string };
  if (url.searchParams.get("state") !== state) throw new Error("That sign-in did not start here. Try again.");
  const got = await tokens({ grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: url.origin + CALLBACK });
  try {
    localStorage.setItem(SEEN, "1");
  } catch {
    /* a private window: the next visit shows the sign-in page */
  }
  return got;
}

export function renew(refresh: string): Promise<Token> {
  return tokens({ grant_type: "refresh_token", refresh_token: refresh });
}
