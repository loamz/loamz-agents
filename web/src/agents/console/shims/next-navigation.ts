import { useCallback, useSyncExternalStore } from "react";

/** The console's pages live under this path in the chat app (`/chat/scheduled`, `/chat/<thread>`); inside it, paths are relative to it. */
export const CONSOLE_BASE = "/chat";
const inside = (path: string) => (path === CONSOLE_BASE || path.startsWith(`${CONSOLE_BASE}/`) ? path.slice(CONSOLE_BASE.length) || "/" : "/");
const outside = (url: string) => (url.startsWith("/") && !(url === CONSOLE_BASE || url.startsWith(`${CONSOLE_BASE}/`) || url.startsWith(`${CONSOLE_BASE}?`)) ? `${CONSOLE_BASE}${url === "/" ? "" : url}` : url);

/** The console calls `history.pushState("/scheduled")` and expects its router to notice (Next patched history for it). Same here, plus the path prefix. */
let patched = 0;
export function installHistory(): () => void {
  const push = window.history.pushState.bind(window.history), replace = window.history.replaceState.bind(window.history);
  if (patched++ === 0) {
    window.history.pushState = (state, title, url) => { push(state, title, url == null ? url : outside(String(url))); window.dispatchEvent(new Event("loamz:navigate")); };
    window.history.replaceState = (state, title, url) => { replace(state, title, url == null ? url : outside(String(url))); window.dispatchEvent(new Event("loamz:navigate")); };
  }
  return () => { if (--patched === 0) { window.history.pushState = Object.getPrototypeOf(window.history).pushState; window.history.replaceState = Object.getPrototypeOf(window.history).replaceState; } };
}

const listen = (cb: () => void) => { window.addEventListener("popstate", cb); window.addEventListener("loamz:navigate", cb); return () => { window.removeEventListener("popstate", cb); window.removeEventListener("loamz:navigate", cb); }; };
export const usePathname = () => useSyncExternalStore(listen, () => inside(window.location.pathname), () => "/");
export function useRouter() {
  const go = useCallback((mode: "push" | "replace", url: string) => { window.history[mode === "push" ? "pushState" : "replaceState"](null, "", url); }, []);
  return { push: (url: string, _options?: { scroll?: boolean }) => go("push", url), replace: (url: string, _options?: { scroll?: boolean }) => go("replace", url), back: () => window.history.back(), refresh: () => undefined, prefetch: () => undefined };
}
export const useSearchParams = () => new URLSearchParams(useSyncExternalStore(listen, () => window.location.search, () => ""));
