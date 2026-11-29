import "@fontsource-variable/geist";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import ConsoleApp from "./agents/console/ConsoleApp";
import { setWorkspace } from "./agents/console/lib/fetcher";
import { adopt, adoptHostToken, type Me } from "./api";
import "./design.css";
import { allowedHost } from "./hosts";
import { beginSignIn, endSignIn, finishSignIn } from "./oidc";
import { startTheme } from "./theme";

/** Origins allowed to frame this page and hand it a token, comma separated. Nobody by default. */
const HOSTS = (import.meta.env.VITE_HOST_ORIGINS ?? "").split(",").filter(Boolean);

const claims = (token: string): Record<string, unknown> => {
  const part = token.split(".")[1] ?? "";
  return JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(part.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0)))) as Record<string, unknown>;
};

/** Who the token says is here, for the screen only: the server decides everything from the token itself. */
function meOf(token: string): Me {
  const c = claims(token);
  const roles = (c.realm_access as { roles?: string[] } | undefined)?.roles ?? [];
  return {
    user: String(c.sub ?? ""),
    tenant: null,
    email: (c.email as string | undefined) ?? null,
    name: (c.name as string | undefined) ?? (c.preferred_username as string | undefined) ?? null,
    picture: null,
    status: "approved",
    admin: roles.includes("tenant_admin"),
  };
}

function show(me: Me, onSignOut: () => void) {
  const root = document.getElementById("root");
  if (root) createRoot(root).render(<StrictMode><div className="h-dvh"><ConsoleApp me={me} onSignOut={onSignOut} /></div></StrictMode>);
}

/** The host's own surfaces and hover colour, so the two sidebars, the page and the rows are the same colours as around the frame. Colours only. */
const HOST_COLOURS: readonly [string, string][] = [
  ["--loamz-side2", "--frame"],
  ["--loamz-background", "--background"],
  ["--loamz-card-hover", "--card-hover"],
];
const COLOUR = /^(#[0-9a-fA-F]{3,8}|rgba?\([0-9.,\s%]+\)|oklch\([0-9.,\s%/]+\)|hsl\([0-9.,\s%]+\))$/;
function adoptHostColours(tokens: Record<string, string> | undefined) {
  if (!tokens || typeof tokens !== "object") return;
  for (const [from, to] of HOST_COLOURS) {
    const v = tokens[from];
    if (typeof v === "string" && v.length <= 64 && COLOUR.test(v.trim())) document.documentElement.style.setProperty(to, v.trim());
  }
}

/** Framed: wait for the host's token, which it sends again each time it renews it. */
function framed() {
  let shown = false;
  document.documentElement.classList.add("framed");
  window.addEventListener("message", (e: MessageEvent) => {
    const d = e.data as { loamz?: string; token?: string; workspace?: string; dark?: boolean; tokens?: Record<string, string> } | null;
    if (!allowedHost(e.origin, HOSTS) || e.source !== window.parent || d?.loamz !== "agents-token" || !d.token) return;
    adoptHostToken(d.token);
    if (d.dark !== undefined) document.documentElement.classList.toggle("dark", d.dark);
    adoptHostColours(d.tokens);
    if (!shown) {
      setWorkspace(d.workspace ?? null);
      shown = true;
      show(meOf(d.token), () => window.parent.postMessage({ loamz: "agents-sign-out" }, e.origin));
    }
  });
  // Says only that it is ready, to whoever framed it; a token is taken from an allowed host alone.
  window.parent.postMessage({ loamz: "agents-ready" }, "*");
}

async function standalone() {
  const token = await finishSignIn(window.location.href);
  if (!token) return beginSignIn();
  adopt(token);
  history.replaceState(null, "", "/");
  show(meOf(token.accessToken), () => endSignIn(token.idToken));
}

startTheme();
if (window.parent !== window) framed();
else void standalone();
