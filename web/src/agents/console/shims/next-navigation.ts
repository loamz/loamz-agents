import { useCallback, useSyncExternalStore } from "react";

/** Stand-ins for `next/navigation`, backed by the browser's address and history. */
const listen = (cb: () => void) => { window.addEventListener("popstate", cb); window.addEventListener("loamz:navigate", cb); return () => { window.removeEventListener("popstate", cb); window.removeEventListener("loamz:navigate", cb); }; };
export const usePathname = () => useSyncExternalStore(listen, () => window.location.pathname, () => "/");
export function useRouter() {
  const go = useCallback((mode: "push" | "replace", url: string) => { window.history[mode === "push" ? "pushState" : "replaceState"](null, "", url); window.dispatchEvent(new Event("loamz:navigate")); }, []);
  return { push: (url: string, _options?: { scroll?: boolean }) => go("push", url), replace: (url: string, _options?: { scroll?: boolean }) => go("replace", url), back: () => window.history.back(), refresh: () => undefined, prefetch: () => undefined };
}
export const useSearchParams = () => new URLSearchParams(useSyncExternalStore(listen, () => window.location.search, () => ""));
