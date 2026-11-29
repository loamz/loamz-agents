/** Small, pure helpers for showing things to people. */

export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  const first = [...(words[0] ?? "")][0] ?? "?";
  const second = words.length > 1 ? ([...(words.at(-1) ?? "")][0] ?? "") : "";
  return (first + second).toUpperCase();
}

/** A steady colour for a name, so the same person always looks the same. */
export function hue(name: string): number {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.codePointAt(0)!) % 360;
  return h;
}

/** The colours of a picture stand-in: a solid colour that is steady for a name, with initials that stay readable on it. */
export function avatarColors(name: string): { background: string; color: string } {
  const h = hue(name);
  // Warm yellow, green and cyan hues (30°–199°) have high luminance at 42% lightness; black initials reach >= 4.56:1 contrast.
  return { background: `hsl(${h} 45% 42%)`, color: h >= 30 && h <= 199 ? "#000000" : "#ffffff" };
}

const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** "14:05" today; otherwise the weekday within the last week; otherwise the date. */
export function listTime(ms: number, now = new Date()): string {
  const d = new Date(ms);
  if (sameDay(d, now)) return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = (now.getTime() - d.getTime()) / 86_400_000;
  if (days < 7) return d.toLocaleDateString([], { weekday: "short" });
  return d.toLocaleDateString([], { day: "numeric", month: "short" });
}

export function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/** "Today", "Yesterday", or the date: the label above a run of messages from one day. */
export function dayLabel(ms: number, now = new Date()): string {
  const d = new Date(ms);
  if (sameDay(d, now)) return "Today";
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (sameDay(d, yesterday)) return "Yesterday";
  return d.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
}

/** Whether two moments fall on different days, so a label belongs between them. */
export function newDay(a: number | undefined, b: number): boolean {
  return a === undefined || !sameDay(new Date(a), new Date(b));
}

/** Messages from one sender within five minutes sit together under one name. */
export function continues(prev: { from: string; at: number } | undefined, next: { from: string; at: number }): boolean {
  return !!prev && prev.from === next.from && next.at - prev.at < 5 * 60_000 && !newDay(prev.at, next.at);
}
