import { Bot } from "lucide-react";
import { cn } from "../../../../design";
import { useObjectUrl } from "../../../../objectUrl";
import { avatarColors } from "../../../../format";
import { initialOf } from "./text";

export type AvatarProps = {
  name: string;
  src?: string | null;
  className?: string;
  /** Whether this avatar represents an AI bot / agent */
  isBot?: boolean;
  /** Optional custom class for the attached bot badge */
  badgeClassName?: string;
};

/** A person's or agent's picture, or their initial on a solid colour of their own when they have none: the same colours as everywhere else. */
export function Avatar({ name, src, className, isBot, badgeClassName }: AvatarProps) {
  // The picture is fetched with the person's sign-in (an image tag cannot send it); until then, or without one, the initial shows.
  const url = useObjectUrl(src);
  const content = url ? (
    <img src={url} alt="" aria-hidden className={cn("size-9 shrink-0 rounded-full object-cover", className)} />
  ) : (
    <span
      aria-hidden
      className={cn("flex size-9 shrink-0 items-center justify-center rounded-full text-sm font-semibold", className)}
      style={avatarColors(name)}
    >
      {initialOf(name)}
    </span>
  );

  if (!isBot) {
    return content;
  }

  return (
    <span className="relative inline-flex shrink-0">
      {content}
      <span
        aria-label="Bot agent"
        title="Agent"
        className={cn(
          "absolute -bottom-0.5 -right-0.5 flex size-4 items-center justify-center rounded-full bg-accent text-accent-foreground ring-2 ring-card shadow-xs",
          badgeClassName
        )}
      >
        <Bot className="icon-free size-[65%] text-current" strokeWidth={2.5} />
      </span>
    </span>
  );
}
