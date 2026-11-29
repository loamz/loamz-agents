/** Calls the Agents server as the signed-in person. The access token lives only in memory: it comes either from our own sign-in
 * (Keycloak) or, when this page is framed, from the application that frames it. */
import { renew, type Token } from "./oidc";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly title: string,
    detail: string,
  ) {
    super(detail);
  }
}

export interface Me {
  user: string;
  tenant: string | null;
  email: string | null;
  name: string | null;
  picture: string | null;
  status: "new" | "waiting" | "approved" | "declined" | "suspended";
  admin: boolean;
}

let access: string | null = null;
let refresh: string | null = null;
let renewing: Promise<boolean> | null = null;

export function adopt(t: Token): void {
  access = t.accessToken;
  refresh = t.refreshToken;
}

/** The host application's token, handed over again whenever it renews it. */
export function adoptHostToken(token: string): void {
  access = token;
  refresh = null;
}

/** One renewal at a time: Keycloak replaces the refresh token on use, and a second request would look like theft. */
function restore(): Promise<boolean> {
  renewing ??= (async () => {
    try {
      if (!refresh) return false;
      adopt(await renew(refresh));
      return true;
    } catch {
      access = refresh = null;
      return false;
    } finally {
      renewing = null;
    }
  })();
  return renewing;
}

export async function authed(path: string, init: RequestInit = {}): Promise<Response> {
  const go = () => fetch(path, { ...init, headers: { ...init.headers, authorization: `Bearer ${access ?? ""}` } });
  let r = await go();
  if (r.status === 401 && (await restore())) r = await go();
  return r;
}

export async function json<T>(method: string, path: string, body?: unknown): Promise<T> {
  const r = await authed(path, { method, headers: body === undefined ? {} : { "content-type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body) });
  if (!r.ok) {
    const problem = (await r.json().catch(() => ({}))) as { title?: string; detail?: string };
    throw new ApiError(r.status, problem.title ?? "Something went wrong", problem.detail ?? "Try again.");
  }
  return r.status === 204 ? (null as T) : ((await r.json()) as T);
}
