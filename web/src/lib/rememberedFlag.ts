import { useSyncExternalStore } from "react";

const CHANGED = "loamz-remembered-flag";

function subscribe(onChange: () => void): () => void {
  window.addEventListener("storage", onChange);
  window.addEventListener(CHANGED, onChange);
  return () => {
    window.removeEventListener("storage", onChange);
    window.removeEventListener(CHANGED, onChange);
  };
}

function read(key: string): boolean {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

/** A yes or no this browser remembers, such as a folded sidebar. With storage blocked it stays "no". */
export function useRememberedFlag(key: string): [boolean, (value: boolean) => void] {
  const value = useSyncExternalStore(subscribe, () => read(key));
  const set = (next: boolean) => {
    try {
      localStorage.setItem(key, next ? "1" : "0");
    } catch {
      /* not remembered */
    }
    window.dispatchEvent(new Event(CHANGED));
  };
  return [value, set];
}
