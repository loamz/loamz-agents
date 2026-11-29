import { useEffect, useState } from "react";
import { authed } from "./api";

/** A stored picture's key is named by its content, so what a key shows never changes: each is fetched once, with the person's sign-in (an
 * image tag cannot send it), and kept as a local address for the rest of the visit. */
const loaded = new Map<string, Promise<string | null>>();

export function objectUrl(key: string): Promise<string | null> {
  const name = key.replace(/^object:/, "");
  let pending = loaded.get(name);
  if (!pending) {
    pending = authed(`/agents-api/api/v1/files/object?key=${encodeURIComponent(name)}`)
      .then(async (r) => (r.ok ? URL.createObjectURL(await r.blob()) : null))
      .catch(() => null);
    loaded.set(name, pending);
    // A miss is tried again next time it is asked for.
    void pending.then((url) => { if (url === null) loaded.delete(name); });
  }
  return pending;
}

/** The picture stored under `key` as an address an image tag can show, or null while it loads, when there is none, or when it cannot be read. */
export function useObjectUrl(key: string | null | undefined): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setUrl(null);
    if (key) void objectUrl(key).then((u) => { if (live) setUrl(u); });
    return () => { live = false; };
  }, [key]);
  return url;
}
