import type { SVGProps } from "react";

/** The phone's "open the menu" mark: a long line over a short one, left-aligned. Lighter than three equal bars, and the
 *  shape the chat apps people already use on a phone have settled on. Draws in the text colour like any other icon. */
export function MenuIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2.25} strokeLinecap="round" aria-hidden {...props}>
      <path d="M3 8h18" />
      <path d="M3 16h11" />
    </svg>
  );
}
