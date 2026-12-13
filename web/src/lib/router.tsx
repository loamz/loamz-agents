import {
  useCallback,
  useMemo,
  useSyncExternalStore,
  type AnchorHTMLAttributes,
  type MouseEvent,
} from "react";

const NAV_EVENT = "loamz:navigate";

function subscribe(onStoreChange: () => void): () => void {
  window.addEventListener("popstate", onStoreChange);
  window.addEventListener(NAV_EVENT, onStoreChange);
  return () => {
    window.removeEventListener("popstate", onStoreChange);
    window.removeEventListener(NAV_EVENT, onStoreChange);
  };
}

function getSnapshot(): string {
  return window.location.pathname + window.location.search;
}

function getServerSnapshot(): string {
  return "/";
}

function useLocationKey(): string {
  return useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
}

export function normalizePath(path: string): string {
  if (path.length > 1 && path.endsWith("/")) {
    return path.slice(0, -1);
  }
  return path || "/";
}

function navigate(href: string, replace = false): void {
  if (replace) {
    window.history.replaceState(null, "", href);
  } else {
    window.history.pushState(null, "", href);
  }
  window.dispatchEvent(new Event(NAV_EVENT));
}

/** Where the person is, as an address within the console (`/agents?id=…`), always written the same way. */
export function currentPlace(): string {
  return normalizePath(window.location.pathname) + window.location.search;
}

/** Calls `onChange` whenever the person has moved. The answer stops it. */
export function watchPlace(onChange: () => void): () => void {
  return subscribe(onChange);
}

/** Moves without an entry in the history: whoever asked for the move has one. */
export function replacePlace(place: string): void {
  if (place !== currentPlace()) navigate(place, true);
}

export function usePathname(): string {
  const key = useLocationKey();
  const idx = key.indexOf("?");
  return idx === -1 ? key : key.slice(0, idx);
}

export function useSearchParams(): URLSearchParams {
  const key = useLocationKey();
  const idx = key.indexOf("?");
  const search = idx === -1 ? "" : key.slice(idx);
  return useMemo(() => new URLSearchParams(search), [search]);
}

export function useRouter() {
  const push = useCallback((href: string) => navigate(href, false), []);
  const replace = useCallback((href: string) => navigate(href, true), []);
  const back = useCallback(() => window.history.back(), []);
  return useMemo(() => ({ push, replace, back }), [push, replace, back]);
}

export interface LinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {
  href: string;
  replace?: boolean;
}

export function Link({ href, replace = false, onClick, target, ...rest }: LinkProps) {
  const handleClick = (e: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(e);
    if (
      e.defaultPrevented ||
      e.button !== 0 ||
      e.metaKey ||
      e.ctrlKey ||
      e.shiftKey ||
      e.altKey ||
      (target && target !== "_self") ||
      /^(https?:|mailto:|tel:)/.test(href)
    ) {
      return;
    }
    e.preventDefault();
    navigate(href, replace);
  };

  return <a href={href} target={target} onClick={handleClick} {...rest} />;
}
