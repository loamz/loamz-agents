/** Sign-in for everyone through Keycloak: authorization code with PKCE.
 * This page never sees a password. The token is kept in memory only. */

import { runtimeConfig } from "./config";

const KEY = "chat.oidc";
const SEEN = "chat.signed-in";

const CALLBACK = "/auth/callback";
const RETURN = "chat.return";

function b64url(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

function random(bytes: number): string {
  return b64url(crypto.getRandomValues(new Uint8Array(bytes)));
}

async function challengeFor(verifier: string): Promise<string> {
  return b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
}

async function authorizeUrl(origin: string, email: string, verifier: string, state: string, idp = "", action = "", silent = false): Promise<string> {
  const { authority, clientId } = await runtimeConfig();
  const q = new URLSearchParams({
    client_id: clientId,
    response_type: "code",
    scope: "openid profile email",
    redirect_uri: origin + CALLBACK,
    state,
    code_challenge: await challengeFor(verifier),
    code_challenge_method: "S256",
  });
  if (email) q.set("login_hint", email);
  if (idp) q.set("kc_idp_hint", idp);
  if (action) q.set("kc_action", action);
  if (silent) q.set("prompt", "none");
  return `${authority}/protocol/openid-connect/auth?${q}`;
}

export async function beginSignIn(email = "", idp = "", action = "", silent = false): Promise<void> {
  const verifier = random(48);
  const state = random(24);
  // where to come back to: Keycloak always returns to the callback address
  const here = window.location.pathname + window.location.search;
  if (!here.startsWith("/auth/")) sessionStorage.setItem(RETURN, here);
  sessionStorage.setItem(KEY, JSON.stringify({ verifier, state }));
  window.location.assign(await authorizeUrl(window.location.origin, email.trim(), verifier, state, idp, action, silent));
}

async function logoutUrl(idToken: string | null = null): Promise<string> {
  const { authority, clientId } = await runtimeConfig();
  const q = new URLSearchParams({ client_id: clientId, post_logout_redirect_uri: window.location.origin + "/" });
  if (idToken) q.set("id_token_hint", idToken);
  return `${authority}/protocol/openid-connect/logout?${q}`;
}

export async function endSignIn(idToken: string | null = null): Promise<void> {
  try {
    localStorage.removeItem(SEEN);
  } catch {
    /* nothing to forget */
  }
  window.location.assign(await logoutUrl(idToken));
}

/** The page sign-in started from, once. Only a path of this site. */
export function takeReturnPath(): string {
  const saved = sessionStorage.getItem(RETURN);
  sessionStorage.removeItem(RETURN);
  return saved && saved.startsWith("/") && !saved.startsWith("//") && saved !== "/" ? saved : "/chat/";
}

/** True if someone signed in on this browser and has not signed out: Keycloak likely still knows them. */
export function signedInBefore(): boolean {
  try {
    return localStorage.getItem(SEEN) === "1";
  } catch {
    return false;
  }
}

export interface Token {
  accessToken: string;
  expiresIn: number;
  refreshToken: string | null;
  idToken: string | null;
}

async function tokens(form: Record<string, string>): Promise<Token> {
  const { authority, clientId } = await runtimeConfig();
  const r = await fetch(`${authority}/protocol/openid-connect/token`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ client_id: clientId, ...form }),
  });
  if (!r.ok) throw new Error("Sign-in did not complete. Try again.");
  const body = (await r.json()) as { access_token: string; expires_in: number; refresh_token?: string; id_token?: string };
  return { accessToken: body.access_token, expiresIn: body.expires_in, refreshToken: body.refresh_token ?? null, idToken: body.id_token ?? null };
}

const inflight = new Map<string, Promise<Token>>();

export async function finishSignIn(href: string): Promise<Token | null> {
  const url = new URL(href);
  const path = url.pathname.replace(/\/$/, "") || "/";
  if (path !== CALLBACK) return null;
  const stateParam = url.searchParams.get("state") ?? "";
  const existing = stateParam ? inflight.get(stateParam) : undefined;
  if (existing) return existing;

  const saved = sessionStorage.getItem(KEY);
  sessionStorage.removeItem(KEY);
  const code = url.searchParams.get("code");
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
  if (stateParam !== state) throw new Error("That sign-in did not start here. Try again.");

  const promise = (async () => {
    const got = await tokens({ grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: url.origin + CALLBACK });
    try {
      localStorage.setItem(SEEN, "1");
    } catch {
      /* private window */
    }
    return got;
  })();
  inflight.set(stateParam, promise);
  return promise;
}

export function renew(refresh: string): Promise<Token> {
  return tokens({ grant_type: "refresh_token", refresh_token: refresh });
}
