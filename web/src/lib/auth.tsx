import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { createAgentsClient, type MeInfo, type SpaceView } from "./api";
import { runtimeConfig } from "./config";
import { adoptHostColours, allowedHost } from "./hosts";
import { beginSignIn, endSignIn, finishSignIn, renew, signedInBefore, type Token } from "./oidc";
import { startTheme } from "./theme";
import { pickWorkspace, rememberWorkspace, rememberedWorkspace, workspaceMeantByHost } from "./workspaceSelection";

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
  /** The workspace on the screen; empty when there is none to show. */
  workspace: string;
  /** Whether the page around this one chooses the workspace. */
  hostChoosesWorkspace: boolean;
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

/** What the server said of the signed-in person. */
interface Known {
  /** Whom and which workspace of the host it was asked for: anything else on the screen is not theirs. */
  askedFor: string;
  serverMe: MeInfo | null;
  workspaces: SpaceView[];
  meantByHost: string | null;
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
  const [chosenWorkspace, setChosenWorkspace] = useState(rememberedWorkspace);
  const [namedByHost, setNamedByHost] = useState<string | null>(null);
  const [known, setKnown] = useState<Known | null>(null);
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
        if (d.workspace) setNamedByHost(d.workspace);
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
    setChosenWorkspace(ws);
    rememberWorkspace(ws);
  }, []);

  // Whose token it is. A renewal changes the token and not the person, and must leave the screen as it is.
  const person = token ? meFromToken(token).user : null;
  const askedFor = JSON.stringify([person, namedByHost]);

  const askServer = useCallback(async (): Promise<Known | null> => {
    const client = createAgentsClient(token ?? "");
    const [me, spaces] = await Promise.all([client.GET("/api/v1/me"), client.GET("/api/v1/workspaces")]);
    if (!me.data || !spaces.data) return null;

    const workspaces = spaces.data.items;
    const meantByHost = namedByHost ? await workspaceMeantByHost(client, namedByHost, workspaces) : null;
    return { askedFor, serverMe: me.data, workspaces, meantByHost };
  }, [token, namedByHost, askedFor]);

  // Asked again at each renewal, so that a person who was added to a workspace or removed from it soon sees so.
  useEffect(() => {
    if (!token) return;
    let cancelled = false;
    void (async () => {
      const answer = await askServer();
      if (cancelled) return;
      if (answer) {
        setKnown(answer);
        return;
      }
      setError("The Agents server did not accept this sign-in.");
      const nothing = { askedFor, serverMe: null, workspaces: [], meantByHost: null };
      setKnown((before) => (before?.askedFor === askedFor ? before : nothing));
    })();
    return () => {
      cancelled = true;
    };
  }, [token, askedFor, askServer]);

  const refreshWorkspaces = useCallback(async () => {
    const answer = token ? await askServer() : null;
    if (answer) setKnown(answer);
  }, [token, askServer]);

  const workspaceReady = !person || known?.askedFor === askedFor;
  const serverMe = token ? (known?.serverMe ?? null) : null;
  const workspaces = useMemo(() => (token ? (known?.workspaces ?? []) : []), [token, known]);
  const workspace = (namedByHost ? known?.meantByHost : pickWorkspace(chosenWorkspace, workspaces)) ?? "";
  const isWorkspaceAdmin = workspaces.some((w) => w.id === workspace && w.role === "admin");

  useLayoutEffect(() => {
    latestToken = token ?? "";
  }, [token]);
  const api = useMemo(() => (person === null ? null : createAgentsClient(() => latestToken)), [person]);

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
      hostChoosesWorkspace: namedByHost !== null,
      me,
      serverMe,
      workspaces,
      isWorkspaceAdmin,
      api,
      error,
      signIn,
      signOut,
      setWorkspace,
      refreshWorkspaces,
    }),
    [ready, workspaceReady, framed, token, workspace, namedByHost, me, serverMe, workspaces, isWorkspaceAdmin, api, error, signIn, signOut, setWorkspace, refreshWorkspaces],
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
