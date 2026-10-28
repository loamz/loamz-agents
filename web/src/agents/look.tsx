import { createElement, useEffect, useMemo, useState, type ReactElement } from "react";
import { authed } from "../api";

/** The icon and colour a picture has without a photo, by their ids in the server's list (`looks.json` there). */
export type AgentLook = { icon: string; color: string };
export type LookCatalog = { icons: { id: string; label: string; svg: string }[]; colors: { id: string; label: string; tone: string }[] };

let catalog: LookCatalog | null = null;
let pending: Promise<LookCatalog | null> | null = null;

/** The list is fetched once per visit; the screens draw from it as soon as it is here (a picture shows its letter until then). */
export function useLooks(): LookCatalog | null {
  const [have, setHave] = useState(catalog);
  useEffect(() => {
    if (catalog) return;
    pending ??= authed("/agents-api/api/v1/agents/looks")
      .then(async (r) => (r.ok ? ((catalog = (await r.json()) as LookCatalog)) : null))
      .catch(() => null)
      .finally(() => { if (!catalog) pending = null; });
    let live = true;
    void pending.then((c) => { if (live && c) setHave(c); });
    return () => { live = false; };
  }, []);
  return have;
}

const SHAPES = new Set(["path", "circle", "rect", "line", "polyline", "polygon", "ellipse"]);
const ATTRIBUTES = new Set(["d", "cx", "cy", "r", "rx", "ry", "x", "y", "x1", "y1", "x2", "y2", "width", "height", "points"]);

/** The shapes of an icon, as React elements: only the plain shapes and their geometry are read, nothing else from the file is drawn. */
function shapes(svg: string): ReactElement[] {
  const doc = new DOMParser().parseFromString(`<svg xmlns="http://www.w3.org/2000/svg">${svg}</svg>`, "image/svg+xml");
  return Array.from(doc.documentElement.children)
    .filter((node) => SHAPES.has(node.tagName))
    .map((node, i) => createElement(node.tagName, { key: i, ...Object.fromEntries(Array.from(node.attributes).filter((a) => ATTRIBUTES.has(a.name)).map((a) => [a.name, a.value])) }));
}

/** One icon from the list, drawn at `size` in the current text colour. */
export function LookIcon({ svg, size = 20, className }: { svg: string; size?: number; className?: string }) {
  const parts = useMemo(() => shapes(svg), [svg]);
  return (
    <svg aria-hidden width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" className={className}>
      {parts}
    </svg>
  );
}

/** What to draw for a look: its icon and colour from the list, or null (so the picture shows a letter) when it is not there. */
export function resolveLook(look: AgentLook | null | undefined, catalog: LookCatalog | null) {
  if (!look || !catalog) return null;
  const icon = catalog.icons.find((i) => i.id === look.icon);
  const color = catalog.colors.find((c) => c.id === look.color);
  return icon && color ? { svg: icon.svg, tone: color.tone } : null;
}
