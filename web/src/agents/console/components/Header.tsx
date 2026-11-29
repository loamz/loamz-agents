"use client";

/** Room at the top of a conversation on a phone for the menu button that floats there; nothing on a wide screen. */
export function Header({ threadName }: { threadName?: string }) {
  if (!threadName) return null;
  return <div className="h-12 shrink-0 lg:hidden" aria-hidden="true" />;
}
