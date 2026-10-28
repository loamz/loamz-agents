import { Avatar } from "../Avatar";
import { useObjectUrl } from "../objectUrl";
import type { AgentLook } from "./look";

/** An agent's picture, from one place: its photo when it has one, else the icon and colour it was given, else its first letter. */
export function AgentPicture({ name, avatar, look, size = 44, badge = false }: { name: string; avatar?: string | null; look?: AgentLook | null; size?: number; badge?: boolean }) {
  const photo = useObjectUrl(avatar);
  return <Avatar name={name} src={photo} look={look} size={size} agent={badge} />;
}
