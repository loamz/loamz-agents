// The page around the console, when Loamz Data or Loamz Chat shows it in a frame. What the two say to each other is described in
// docs/guides/embedding.md; the host's side of it is `agentsConsole.ts` in loamz-data and loamz-chat.

import { runtimeConfig } from "./config";
import { adoptHostColours, allowedHost } from "./hosts";
import { currentPlace, replacePlace, watchPlace } from "./router";
import { showTheme } from "./theme";

/** For whom the host opens the console, said again each time the token is renewed. */
export interface HostSignIn {
  token: string;
  /** The workspace by the host's own id, when the host chooses it. */
  workspace: string | null;
}

type FromHost =
  | { loamz: "agents-token"; token: string; workspace?: string; dark?: boolean; tokens?: Record<string, string> }
  | { loamz: "agents-go"; place: string };

type ToHost = { loamz: "agents-ready" } | { loamz: "agents-place"; place: string } | { loamz: "agents-sign-out" };

export interface HostLink {
  askToSignOut: () => void;
  leave: () => void;
}

export function isFramed(): boolean {
  return window.parent !== window;
}

/** Tells the host that the console is there, and does what the host says from then on. */
export function linkToHost(onSignIn: (signIn: HostSignIn) => void): HostLink {
  /** Known once it has given a token; before that it is told nothing but "ready". */
  let hostOrigin: string | null = null;
  let allowedOrigins: readonly string[] = [];
  let toldPlace: string | null = null;
  let left = false;

  const tell = (message: ToHost) => {
    if (hostOrigin) window.parent.postMessage(message, hostOrigin);
  };
  const tellPlace = () => {
    const place = currentPlace();
    if (!hostOrigin || place === toldPlace) return;
    toldPlace = place;
    tell({ loamz: "agents-place", place });
  };

  const hear = (event: MessageEvent) => {
    if (event.source !== window.parent || !allowedHost(event.origin, allowedOrigins)) return;
    const message = readMessage(event.data);
    switch (message?.loamz) {
      case "agents-token":
        hostOrigin = event.origin;
        if (message.dark !== undefined) showTheme(message.dark);
        adoptHostColours(message.tokens);
        onSignIn({ token: message.token, workspace: message.workspace || null });
        tellPlace();
        break;
      case "agents-go":
        if (event.origin === hostOrigin) replacePlace(message.place);
        break;
    }
  };

  window.addEventListener("message", hear);
  const stopWatching = watchPlace(tellPlace);
  // Ask for a token only once it is known whose to accept.
  void runtimeConfig().then((config) => {
    if (left) return;
    allowedOrigins = config.frameOrigins;
    const ready: ToHost = { loamz: "agents-ready" };
    window.parent.postMessage(ready, "*");
  });

  return {
    askToSignOut: () => tell({ loamz: "agents-sign-out" }),
    leave: () => {
      left = true;
      window.removeEventListener("message", hear);
      stopWatching();
    },
  };
}

function readMessage(data: unknown): FromHost | null {
  const message = data as Partial<Record<string, unknown>> | null;
  if (message?.loamz === "agents-token" && typeof message.token === "string" && message.token) return message as FromHost;
  if (message?.loamz === "agents-go" && isPlace(message.place)) return { loamz: "agents-go", place: message.place };
  return null;
}

/** An address within the console, and not one of another site (`//example.com`). */
function isPlace(value: unknown): value is string {
  return typeof value === "string" && /^\/(?![/\\])/.test(value);
}
