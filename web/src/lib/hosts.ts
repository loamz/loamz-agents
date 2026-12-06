/** May `origin` frame this page and hand it a token? An entry is an exact origin, or one with `*` as a single whole name
 * (`https://*.data.example.com`: any one workspace site, never the bare domain or a deeper name). */
export function allowedHost(origin: string, hosts: readonly string[]): boolean {
  return hosts.some((host) => new RegExp(`^${host.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, "[a-z0-9-]+")}$`).test(origin));
}

const HOST_COLOURS: readonly [string, string][] = [
  ["--loamz-side2", "--frame"],
  ["--loamz-background", "--background"],
  ["--loamz-card-hover", "--card-hover"],
];

const COLOUR = /^(#[0-9a-fA-F]{3,8}|rgba?\([0-9.,\s%]+\)|oklch\([0-9.,\s%/]+\)|hsl\([0-9.,\s%]+\))$/;

export function adoptHostColours(tokens: Record<string, string> | undefined): void {
  if (!tokens || typeof tokens !== "object") return;
  for (const [from, to] of HOST_COLOURS) {
    const v = tokens[from];
    if (typeof v === "string" && v.length <= 64 && COLOUR.test(v.trim())) {
      document.documentElement.style.setProperty(to, v.trim());
    }
  }
}
