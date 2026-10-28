import type { ReactNode } from "react";
import { PaneHeader } from "../../../../PaneHeader";

type Props = {
  /** Who it is: the shared picture, with the bot badge for an agent. */
  avatar: ReactNode;
  title: string;
  /** The line under the name: what it is for, or "typing…". */
  subtitle: string;
  /** The agent is typing. */
  live?: boolean;
  onBack?: () => void;
  /** The buttons that only an agent has: computer, view, info. */
  children?: ReactNode;
};

/** The top of a conversation with an agent: the same header as a conversation with a person, plus the agent's own buttons. */
export function ChatHeader({ avatar, title, subtitle, live, onBack, children }: Props) {
  return <PaneHeader avatar={avatar} title={title} subtitle={subtitle} live={live} onBack={onBack}>{children}</PaneHeader>;
}
