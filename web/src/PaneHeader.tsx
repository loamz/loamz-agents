import type { ReactNode } from "react";
import { Icon } from "./Icon";

/** The top of every conversation, with a person or with an agent: back (on narrow screens), the picture, the name and the line under it, and the
 * buttons at the right. One header for both: what only an agent has goes in `children`. */
export function PaneHeader({ avatar, title, subtitle, live = false, onBack, children }: { avatar: ReactNode; title: ReactNode; subtitle: ReactNode; /** Someone is typing: the line under the name shows in the live colour. */ live?: boolean; onBack?: () => void; children?: ReactNode }) {
  return (
    <header className="pane-head">
      {onBack && <button type="button" className="btn icon ghost only-narrow" onClick={onBack} aria-label="Back to chats"><Icon name="back" /></button>}
      {avatar}
      <div className="grow">
        <h2 className="clip">{title}</h2>
        <p className={live ? "sub clip text-success font-medium" : "sub clip"}>{subtitle}</p>
      </div>
      {children}
    </header>
  );
}
