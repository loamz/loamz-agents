/** May `origin` frame this page and hand it a token? An entry is an exact origin, or one with `*` as a single whole name
 * (`https://*.data.example.com`: any one workspace site, never the bare domain or a deeper name). */
export function allowedHost(origin: string, hosts: readonly string[]): boolean {
  return hosts.some((host) => new RegExp(`^${host.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace("*", "[a-z0-9-]+")}$`).test(origin));
}
