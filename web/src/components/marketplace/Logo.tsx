import {
  BadgeCheck,
  BookOpen,
  Bot,
  Bug,
  Building2,
  CalendarCheck,
  CalendarDays,
  ChartColumn,
  ClipboardList,
  CloudSun,
  Code,
  Coins,
  Database,
  FileSpreadsheet,
  FileText,
  Folder,
  Globe,
  GraduationCap,
  HardDrive,
  Image,
  ListChecks,
  Mail,
  Music,
  Network,
  NotebookText,
  Package,
  Plug,
  ScanSearch,
  Search,
  ShieldCheck,
  Sparkles,
  SquareKanban,
  Target,
  Telescope,
  Terminal,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { cn } from "@/src/design";
import type { Listing, MarketKind } from "@/src/lib/api";

const glyphs: Record<string, LucideIcon> = {
  Building2,
  CloudSun,
  Coins,
  GraduationCap,
  Package,
  BookOpen,
  Image,
  Bug,
  ChartColumn,
  ClipboardList,
  Code,
  Database,
  FileSpreadsheet,
  Network,
  ScanSearch,
  ShieldCheck,
  Target,
  Telescope,
  NotebookText,
  ListChecks,
  SquareKanban,
  FileText,
  Globe,
  Folder,
  Terminal,
  HardDrive,
  Mail,
  CalendarDays,
  CalendarCheck,
  Music,
  Search,
  Wrench,
  Plug,
  Bot,
  Sparkles,
};

const kindGlyph: Record<MarketKind, LucideIcon> = {
  skill: Sparkles,
  tool: Wrench,
  connector: Plug,
  agent: Bot,
  plugin: Package,
};

/** Brand colours for the vendors we show, so each one is recognisable at a glance; the rest get a neutral tile with their symbol. */
const brands: Record<string, { bg: string; fg: string; letter: string }> = {
  notion: { bg: "#ffffff", fg: "#111111", letter: "N" },
  linear: { bg: "#5e6ad2", fg: "#ffffff", letter: "L" },
  todoist: { bg: "#e44332", fg: "#ffffff", letter: "T" },
  atlassian: { bg: "#0052cc", fg: "#ffffff", letter: "A" },
  calendly: { bg: "#006bff", fg: "#ffffff", letter: "C" },
  "cal-com": { bg: "#111827", fg: "#ffffff", letter: "C" },
  fastmail: { bg: "#0067b9", fg: "#ffffff", letter: "F" },
  robin: { bg: "#6d4cff", fg: "#ffffff", letter: "R" },
  stripe: { bg: "#635bff", fg: "#ffffff", letter: "S" },
  exa: { bg: "#1f40ed", fg: "#ffffff", letter: "E" },
  context7: { bg: "#059669", fg: "#ffffff", letter: "7" },
};

/** A colour for each of our own skills and tools (and the built-in ones), so they are told apart at a glance like the vendors' logos. */
export const TONES: Record<string, string> = {
  "data-analysis": "#14b8a6",
  "web-development": "#3b82f6",
  "software-architecture": "#8b5cf6",
  "code-review": "#6366f1",
  debugging: "#ef4444",
  "api-testing": "#0ea5e9",
  "lead-finding": "#f97316",
  "deep-research": "#06b6d4",
  "project-planning": "#10b981",
  "spreadsheet-reports": "#22c55e",
  "sql-and-databases": "#f59e0b",
  "product-requirements": "#ec4899",
  "security-review": "#e11d48",
  documents: "#eab308",
  "web-search": "#3b82f6",
  "read-page": "#0ea5e9",
  wikipedia: "#64748b",
  "image-generation": "#d946ef",
  "code-interpreter": "#22c55e",
  "loamz-data": "#14b8a6",
  weather: "#38bdf8",
  currency: "#eab308",
  papers: "#8b5cf6",
  packages: "#f97316",
  manage_tasks: "#10b981",
  rich_ui: "#ec4899",
  ask_agent: "#a855f7",
  "plugin-development": "#3b82f6",
  "plugin-data": "#14b8a6",
  "plugin-sales": "#f97316",
  "plugin-planning": "#10b981",
  "plugin-research": "#06b6d4",
  "plugin-security": "#e11d48",
};

/** A rounded tile with a coloured symbol on a tint of the same colour: readable on dark and light alike. */
export function IconTile({
  icon: Glyph,
  tone,
  size = 40,
  className,
}: {
  icon: LucideIcon;
  tone?: string;
  size?: number;
  className?: string;
}) {
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center rounded-[22%] text-muted",
        !tone && "border border-border/60 bg-badge",
        className,
      )}
      style={{
        width: size,
        height: size,
        ...(tone ? { background: `color-mix(in srgb, ${tone} 18%, transparent)`, color: tone } : {}),
      }}
    >
      <Glyph className="icon-free" size={size * 0.5} strokeWidth={1.9} />
    </span>
  );
}

export function Logo({
  item,
  size = 40,
  className,
}: {
  item: Pick<Listing, "id" | "icon" | "kind">;
  size?: number;
  className?: string;
}) {
  const brand = brands[item.id];
  const Glyph = glyphs[item.icon] ?? kindGlyph[item.kind] ?? Plug;
  if (!brand && TONES[item.id]) {
    return <IconTile icon={Glyph} tone={TONES[item.id]} size={size} className={className} />;
  }
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center rounded-[22%] border border-border/60 bg-badge text-muted",
        className,
      )}
      style={{
        width: size,
        height: size,
        ...(brand ? { background: brand.bg, color: brand.fg, borderColor: "transparent" } : {}),
      }}
    >
      {brand ? (
        <span style={{ fontSize: size * 0.5, fontWeight: 700, lineHeight: 1 }}>{brand.letter}</span>
      ) : (
        <Glyph size={size * 0.5} strokeWidth={1.75} />
      )}
    </span>
  );
}

const trustText = {
  verified: "Checked by Loamz",
  publisher: "Made by the service itself",
  community: "Community",
} as const;

export const trustLabel = (item: Pick<Listing, "trust" | "publisher">) =>
  item.trust === "publisher" ? `Made by ${item.publisher}, checked by Loamz` : trustText[item.trust];

/** The check beside a name, like the verified mark in the apps people already know. Community items get none. */
export function TrustMark({ item }: { item: Pick<Listing, "trust" | "publisher"> }) {
  if (item.trust === "community") return null;
  return (
    <BadgeCheck size={15} className="shrink-0 text-accent" aria-label={trustLabel(item)} role="img">
      <title>{trustLabel(item)}</title>
    </BadgeCheck>
  );
}
