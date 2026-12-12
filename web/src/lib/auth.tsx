import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { createAgentsClient, type MeInfo, type SpaceView } from "./api";
import { runtimeConfig } from "./config";
import { adoptHostColours, allowedHost } from "./hosts";
import { beginSignIn, endSignIn, finishSignIn, renew, signedInBefore, type Token } from "./oidc";
import { startTheme } from "./theme";
import {
  clearStoredWorkspace,
  resolveWorkspaceSelection,
  saveStoredWorkspace,
  WS_STORAGE_KEY,
} from "./workspaceSelection";

export interface Me {
  user: string;
  email: string | null;
  name: string | null;
  admin: boolean;
}

interface AuthState {
  ready: boolean;
  workspaceReady: boolean;
  framed: boolean;
  token: string | null;
  workspace: string;
  me: Me | null;
  serverMe: MeInfo | null;
  workspaces: SpaceView[];
  isWorkspaceAdmin: boolean;
  /** One client for as long as the same person is signed in: screens reload for a new person, not a renewed token. */
  api: ReturnType<typeof createAgentsClient> | null;
  error: string | null;
  signIn: () => void;
  signOut: () => void;
  setWorkspace: (ws: string) => void;
  refreshWorkspaces: () => Promise<void>;
}

const AuthContext = createContext<AuthState | null>(null);

/** The token of the one signed-in session, as last renewed. Read when a request is made. */
let latestToken = "";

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
    saveStoredWorkspace(q);
    return q;
  }
  try {
    return localStorage.getItem(WS_STORAGE_KEY) || "default";
  } catch {
    return "default";
  }
}

const emptySubscribe = () => () => {};

function clearTimer(timerRef: { current: ReturnType<typeof setTimeout> | null }) {
  if (timerRef.current) clearTimeout(timerRef.current);
  timerRef.current = null;
}

function scheduleTokenRefresh(
  timerRef: { current: ReturnType<typeof setTimeout> | null },
  setToken: (t: string | null) => void,
  setIdToken: (t: string | null) => void,
  t: Token,
) {
  clearTimer(timerRef);
  if (!t.refreshToken || !t.expiresIn) return;
  const delayMs = Math.max(10_000, (t.expiresIn - 30) * 1000);
  const rt = t.refreshToken;
  timerRef.current = setTimeout(async () => {
    try {
      const next = await renew(rt);
      setToken(next.accessToken);
      if (next.idToken) setIdToken(next.idToken);
      scheduleTokenRefresh(timerRef, setToken, setIdToken, next);
    } catch {
      setToken(null);
    }
  }, delayMs);
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const framed = useSyncExternalStore(
    emptySubscribe,
    () => window.parent !== window,
    () => false,
  );
  const [token, setToken] = useState<string | null>(null);
  const [idToken, setIdToken] = useState<string | null>(null);
  const [workspace, setWorkspaceState] = useState<string>(initialStandaloneWorkspace);
  const [serverMe, setServerMe] = useState<MeInfo | null>(null);
  const [workspaces, setWorkspaces] = useState<SpaceView[]>([]);
  const [loadedFor, setLoadedFor] = useState<string | null>(null);
  const [isWorkspaceAdmin, setIsWorkspaceAdmin] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const hostOriginRef = useRef<string | null>(null);
  const refreshTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const scheduleRefresh = useCallback(
    (t: Token) => scheduleTokenRefresh(refreshTimerRef, setToken, setIdToken, t),
    [],
  );

  useEffect(() => {
    const stopTheme = startTheme();
    const isFramed = typeof window !== "undefined" && window.parent !== window;

    if (isFramed) {
      document.documentElement.classList.add("framed");
      let frames: readonly string[] = [];
      let gone = false;
      const onMessage = (e: MessageEvent) => {
        const d = e.data as {
          loamz?: string;
          token?: string;
          workspace?: string;
          dark?: boolean;
          tokens?: Record<string, string>;
        } | null;
        if (!allowedHost(e.origin, frames) || e.source !== window.parent || d?.loamz !== "agents-token" || !d.token) {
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
      // Ask for a token only once it is known whose to accept.
      void runtimeConfig().then((config) => {
        if (gone) return;
        frames = config.frameOrigins;
        window.parent.postMessage({ loamz: "agents-ready" }, "*");
      });
      return () => {
        gone = true;
        window.removeEventListener("message", onMessage);
        stopTheme();
      };
    }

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
        // A reload forgets the token, which is only held in memory. Keycloak's own session gives a new one without asking;
        // if that has ended too, it comes back saying so and the sign-in card is shown.
        if (signedInBefore()) {
          await beginSignIn("", "", "", true);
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
      clearTimer(refreshTimerRef);
      stopTheme();
    };
  }, [scheduleRefresh]);

  const setWorkspace = useCallback((ws: string) => {
    setWorkspaceState(ws);
    saveStoredWorkspace(ws);
  }, []);

  const refreshWorkspaces = useCallback(async () => {
    if (!token) return;
    const api = createAgentsClient(token);
    const res = await api.GET("/api/v1/workspaces");
    if (res.data) {
      setWorkspaces(res.data.items);
      const resolved = resolveWorkspaceSelection(workspace, res.data.items);
      if (resolved.staleCleared) clearStoredWorkspace();
      if (resolved.workspace && resolved.workspace !== workspace) {
        setWorkspace(resolved.workspace);
      }
    }
  }, [token, workspace, setWorkspace]);

  // Fetch /api/v1/me when token is available to detect standalone mode
  useEffect(() => {
    if (!token) return;
    let cancelled = false;
    const api = createAgentsClient(token);
    void (async () => {
      const meRes = await api.GET("/api/v1/me");
      if (cancelled) return;
      if (!meRes.data) {
        setError("The Agents server did not accept this sign-in.");
        setLoadedFor(meFromToken(token).user);
        return;
      }
      if (meRes.data.standalone) {
        const wsRes = await api.GET("/api/v1/workspaces");
        if (!cancelled && wsRes.data) {
          setWorkspaces(wsRes.data.items);
          const resolved = resolveWorkspaceSelection(workspace, wsRes.data.items);
          if (resolved.staleCleared) clearStoredWorkspace();
          if (resolved.workspace && resolved.workspace !== workspace) {
            setWorkspace(resolved.workspace);
          }
        }
      }
      if (!cancelled) {
        setServerMe(meRes.data);
        setLoadedFor(meFromToken(token).user);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [token, workspace, setWorkspace]);

  // Whose token it is. A renewal changes the token and not the person, and must leave the screen as it is.
  const person = token ? meFromToken(token).user : null;
  const workspaceReady = !person || loadedFor === person;

  useLayoutEffect(() => {
    latestToken = token ?? "";
  }, [token]);
  const api = useMemo(() => (person === null ? null : createAgentsClient(() => latestToken)), [person]);

  const effectiveServerMe = token ? serverMe : null;
  const effectiveWorkspaces = useMemo(() => (token ? workspaces : []), [token, workspaces]);

  // What the person is in the workspace: it decides which admin screens are shown.
  useEffect(() => {
    if (!token || !workspace || !effectiveServerMe) return;
    if (effectiveServerMe.standalone && !effectiveWorkspaces.some((w) => w.id === workspace)) {
      return;
    }
    let cancelled = false;
    const api = createAgentsClient(token);
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/standing", {
        params: { path: { ws: workspace } },
      });
      if (!cancelled) {
        setIsWorkspaceAdmin(res.data?.role === "admin");
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [token, workspace, effectiveServerMe, effectiveWorkspaces]);

  const effectiveIsAdmin =
    Boolean(token && workspace && effectiveServerMe) &&
    (!effectiveServerMe?.standalone || effectiveWorkspaces.some((w) => w.id === workspace)) &&
    isWorkspaceAdmin;

  const signIn = useCallback(() => {
    setError(null);
    void beginSignIn();
  }, []);

  const signOut = useCallback(() => {
    if (framed && hostOriginRef.current) {
      window.parent.postMessage({ loamz: "agents-sign-out" }, hostOriginRef.current);
      return;
    }
    void endSignIn(idToken);
  }, [framed, idToken]);

  const me = useMemo(() => (token ? meFromToken(token) : null), [token]);

  const value = useMemo<AuthState>(
    () => ({
      ready,
      workspaceReady,
      framed,
      token,
      workspace,
      me,
      serverMe: effectiveServerMe,
      workspaces: effectiveWorkspaces,
      isWorkspaceAdmin: effectiveIsAdmin,
      api,
      error,
      signIn,
      signOut,
      setWorkspace,
      refreshWorkspaces,
    }),
    [ready, workspaceReady, framed, token, workspace, me, effectiveServerMe, effectiveWorkspaces, effectiveIsAdmin, api, error, signIn, signOut, setWorkspace, refreshWorkspaces],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthState {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used inside AuthProvider");
  return ctx;
}

export function useAgentsApi() {
  return useAuth().api;
}
