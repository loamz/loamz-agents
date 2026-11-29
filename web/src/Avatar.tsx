import { useState } from "react";
import { avatarColors, initials } from "./format";
import { Icon } from "./Icon";
import { LookIcon, resolveLook, useLooks, type AgentLook } from "./agents/look";

/** A round picture stand-in: initials on a steady colour, or the bot mark for an AI helper. */
export function Avatar({ name, bot = false, size = 44, src, agent = false, look = null }: { name: string; bot?: boolean; size?: number; src?: string | null; /** An agent is in this chat: a small bot sits at the picture's bottom right. */ agent?: boolean; /** An icon on a colour, shown when there is no picture (an agent's own choice). */ look?: AgentLook | null }) {
  const [broken, setBroken] = useState(false);
  const colors = avatarColors(name);
  const style = { width: size, height: size, fontSize: size * 0.4, background: bot ? undefined : colors.background, color: bot ? undefined : colors.color };
  const picture = !bot && src && !broken ? src : null;
  const looks = useLooks();
  const tile = !picture && !bot ? resolveLook(look, looks) : null;
  const face = tile ? (
    <span className="avatar" style={{ width: size, height: size, background: `color-mix(in srgb, ${tile.tone} 24%, transparent)`, color: tile.tone }} aria-hidden="true">
      <LookIcon svg={tile.svg} size={size * 0.52} />
    </span>
  ) : (
    <span className={bot ? "avatar bot" : "avatar"} style={picture ? { ...style, background: "transparent" } : style} aria-hidden="true" data-initials={picture || bot ? undefined : initials(name)}>
      {picture ? (
        // No referrer: the picture's host is told nothing about which page asked.
        <img src={picture} alt="" referrerPolicy="no-referrer" onError={() => setBroken(true)} />
      ) : bot ? <Icon name="bot" size={size * 0.55} /> : null}
    </span>
  );
  if (!agent) return face;
  const badge = Math.max(14, Math.round(size * 0.36));
  return (
    <span className="relative inline-flex shrink-0" title="An AI helper is in this chat">
      {face}
      <span aria-hidden="true" className="absolute -bottom-0.5 -right-0.5 flex items-center justify-center rounded-full bg-accent text-accent-foreground ring-2 ring-background" style={{ width: badge, height: badge }}>
        <Icon name="bot" size={Math.round(badge * 0.62)} />
      </span>
    </span>
  );
}

/** The small label that tells everyone, wherever they see the name, that this member is an AI. */
export function BotBadge() {
  return (
    <span className="chip bot-chip" title="This is an AI helper, not a person">
      <Icon name="bot" size={12} /> AI helper
    </span>
  );
}

/** Just the bot mark, beside an agent's name above its message: the words are in the header and the member list, not on every message. */
export function BotMark() {
  return <span className="bot-mark" role="img" aria-label="AI helper" title="AI helper"><Icon name="bot" size={14} /></span>;
}
