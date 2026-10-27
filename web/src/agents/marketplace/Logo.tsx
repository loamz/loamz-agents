import { BadgeCheck, Bot, CalendarCheck, CalendarDays, FileText, Folder, Globe, HardDrive, ListChecks, Mail, Music, NotebookText, Plug, Search, Sparkles, SquareKanban, Terminal, Wrench, type LucideIcon } from "lucide-react";
import { cn } from "../../design";
import type { Listing } from "./api";

const glyphs: Record<string, LucideIcon> = { NotebookText, ListChecks, SquareKanban, FileText, Globe, Folder, Terminal, HardDrive, Mail, CalendarDays, CalendarCheck, Music, Search, Wrench, Plug, Bot, Sparkles };
const kindGlyph: Record<string, LucideIcon> = { Skill: Sparkles, Tool: Wrench, Connector: Plug, Agent: Bot };

/** Brand colours for the vendors we show, so each one is recognisable at a glance; the rest get a neutral tile with their symbol. */
const brands: Record<string, { bg: string; fg: string; letter: string }> = {
  notion: { bg: "#ffffff", fg: "#111111", letter: "N" },
  linear: { bg: "#5e6ad2", fg: "#ffffff", letter: "L" },
  todoist: { bg: "#e44332", fg: "#ffffff", letter: "T" },
};

export function Logo({ item, size = 40, className }: { item: Pick<Listing, "id" | "icon" | "kind">; size?: number; className?: string }) {
  const brand = brands[item.id];
  const Glyph = glyphs[item.icon] ?? kindGlyph[item.kind] ?? Plug;
  return (
    <span aria-hidden className={cn("grid shrink-0 place-items-center rounded-[22%] border border-border/60 bg-badge text-muted", className)}
      style={{ width: size, height: size, ...(brand ? { background: brand.bg, color: brand.fg, borderColor: "transparent" } : {}) }}>
      {brand ? <span style={{ fontSize: size * 0.5, fontWeight: 700, lineHeight: 1 }}>{brand.letter}</span> : <Glyph size={size * 0.5} strokeWidth={1.75} />}
    </span>
  );
}

const trustText = { verified: "Checked by Loamz", publisher: "Made by the service itself", community: "Community" } as const;
export const trustLabel = (item: Pick<Listing, "trust" | "publisher">) =>
  item.trust === "publisher" ? `Made by ${item.publisher}, checked by Loamz` : trustText[item.trust];

/** The check beside a name, like the verified mark in the apps people already know. Community items get none. */
export function TrustMark({ item }: { item: Pick<Listing, "trust" | "publisher"> }) {
  if (item.trust === "community") return null;
  return <BadgeCheck size={15} className="shrink-0 text-accent" aria-label={trustLabel(item)} role="img"><title>{trustLabel(item)}</title></BadgeCheck>;
}
