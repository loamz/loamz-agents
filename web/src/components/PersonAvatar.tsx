import { cn } from "@/src/design";

/** Each is dark enough for white letters on it, in the light theme and the dark one. */
const COLOURS = [
  "#7c3aed",
  "#2563eb",
  "#0f766e",
  "#b45309",
  "#be185d",
  "#4f46e5",
  "#15803d",
  "#475569",
] as const;

/** Two letters for the person: of their first and last name, or the first two of the only name. */
export function initials(name: string): string {
  const words = (name.split("@")[0] ?? "").split(/[\s._-]+/).filter(Boolean);
  const [first = "?"] = words;
  const last = words.at(-1) ?? "";
  return (words.length > 1 ? first.charAt(0) + last.charAt(0) : first.slice(0, 2)).toUpperCase();
}

/** The same person has the same colour everywhere. */
function colourOf(subject: string): string {
  let sum = 0;
  for (const letter of subject) sum = (sum * 31 + letter.charCodeAt(0)) % 9973;
  return COLOURS[sum % COLOURS.length] ?? COLOURS[0];
}

export function PersonAvatar({
  subject,
  name,
  className,
}: {
  subject: string;
  name: string;
  className?: string;
}) {
  return (
    <span
      aria-hidden
      className={cn(
        "flex size-7 shrink-0 select-none items-center justify-center rounded-full text-2xs font-semibold text-white",
        className,
      )}
      style={{ background: colourOf(subject) }}
    >
      {initials(name)}
    </span>
  );
}
