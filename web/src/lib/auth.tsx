"use client";

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createAgentsClient } from "./api";
import { adoptHostColours, allowedHost, HOST_ORIGINS } from "./hosts";
import { beginSignIn, endSignIn, finishSignIn, renew, type Token } from "./oidc";
import { startTheme } from "./theme";

export interface Me {
  user: string;
  email: string | null;
  name: string | null;
  admin: boolean;
}

interface AuthState {
  ready: boolean;
  framed: boolean;
  token: string | null;
  workspace: string;
  me: Me | null;
  error: string | null;
  signIn: () => void;
  signOut: () => void;
  setWorkspace: (ws: string) => void;
}

const AuthContext = createContext<AuthState | null>(null);

const WS_KEY = "agents.workspace";

function decodeClaims(token: string): Record<string, unknown> {
  try {
    const part = token.split(".")[1] ?? "";
    const json = new TextDecoder().decode(
      Uint8Array.from(atob(part.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0)),
    );
    return JSON.parse(json) as Record<string, unknown>;
  } catch {
    return {};
  }
}

function meFromToken(token: string): Me {
  const c = decodeClaims(token);
  const roles = (c.realm_access as { roles?: string[] } | undefined)?.roles ?? [];
  return {
    user: String(c.sub ?? ""),
    email: (c.email as string | undefined) ?? null,
    name: (c.name as string | undefined) ?? (c.preferred_username as string | undefined) ?? null,
    admin: roles.includes("tenant_admin"),
  };
}

function initialStandaloneWorkspace(): string {
  if (typeof window === "undefined") return "default";
  const q = new URLSearchParams(window.location.search).get("ws");
  if (q) {
    try {
      localStorage.setItem(WS_KEY, q);
    } catch {
      /* ignore */
    }
    return q;
  }
  try {
    return localStorage.getItem(WS_KEY) || "default";
  } catch {
    return "default";
  }
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [framed, setFramed] = useState(false);
  const [token, setToken] = useState<string | null>(null);
  const [idToken, setIdToken] = useState<string | null>(null);
  const [workspace, setWorkspaceState] = useState<string>("default");
  const [error, setError] = useState<string | null>(null);
  const hostOriginRef = useRef<string | null>(null);
  const refreshTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const scheduleRefresh = useCallback((t: Token) => {
    if (refreshTimerRef.current) clearTimeout(refreshTimerRef.current);
    if (!t.refreshToken || !t.expiresIn) return;
    const delayMs = Math.max(10_000, (t.expiresIn - 30) * 1000);
    const rt = t.refreshToken;
    refreshTimerRef.current = setTimeout(async () => {
      try {
        const next = await renew(rt);
        setToken(next.accessToken);
        if (next.idToken) setIdToken(next.idToken);
        scheduleRefresh(next);
      } catch {
        setToken(null);
      }
    }, delayMs);
  }, []);

  useEffect(() => {
    const stopTheme = startTheme();
    const isFramed = typeof window !== "undefined" && window.parent !== window;
    setFramed(isFramed);

    if (isFramed) {
      document.documentElement.classList.add("framed");
      const onMessage = (e: MessageEvent) => {
        const d = e.data as {
          loamz?: string;
          token?: string;
          workspace?: string;
          dark?: boolean;
          tokens?: Record<string, string>;
        } | null;
        if (!allowedHost(e.origin, HOST_ORIGINS) || e.source !== window.parent || d?.loamz !== "agents-token" || !d.token) {
          return;
        }
        hostOriginRef.current = e.origin;
        setToken(d.token);
        if (d.workspace) setWorkspaceState(d.workspace);
        if (d.dark !== undefined) {
          document.documentElement.classList.toggle("dark", d.dark);
          document.documentElement.style.colorScheme = d.dark ? "dark" : "light";
        }
        adoptHostColours(d.tokens);
        setReady(true);
      };
      window.addEventListener("message", onMessage);
      window.parent.postMessage({ loamz: "agents-ready" }, "*");
      return () => {
        window.removeEventListener("message", onMessage);
        stopTheme();
      };
    }

    setWorkspaceState(initialStandaloneWorkspace());

    let cancelled = false;
    (async () => {
      try {
        const tok = await finishSignIn(window.location.href);
        if (cancelled) return;
        if (tok) {
          setToken(tok.accessToken);
          setIdToken(tok.idToken);
          scheduleRefresh(tok);
          setReady(true);
          return;
        }
        setReady(true);
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "Sign-in failed");
          setReady(true);
        }
      }
    })();

    return () => {
      cancelled = true;
      if (refreshTimerRef.current) clearTimeout(refreshTimerRef.current);
      stopTheme();
    };
  }, [scheduleRefresh]);

  const signIn = useCallback(() => {
    setError(null);
    void beginSignIn();
  }, []);

  const signOut = useCallback(() => {
    if (framed && hostOriginRef.current) {
      window.parent.postMessage({ loamz: "agents-sign-out" }, hostOriginRef.current);
      return;
    }
    endSignIn(idToken);
  }, [framed, idToken]);

  const setWorkspace = useCallback((ws: string) => {
    setWorkspaceState(ws);
    try {
      localStorage.setItem(WS_KEY, ws);
    } catch {
      /* ignore */
    }
  }, []);

  const me = useMemo(() => (token ? meFromToken(token) : null), [token]);

  const value = useMemo<AuthState>(
    () => ({ ready, framed, token, workspace, me, error, signIn, signOut, setWorkspace }),
    [ready, framed, token, workspace, me, error, signIn, signOut, setWorkspace],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthState {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used inside AuthProvider");
  return ctx;
}

export function useAgentsApi() {
  const { token } = useAuth();
  return useMemo(() => (token ? createAgentsClient(token) : null), [token]);
}
