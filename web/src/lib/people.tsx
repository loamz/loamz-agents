import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { type MemberView } from "./api";
import { useAgentsApi, useAuth } from "./auth";
import { requireData, useWorkspaceLoad } from "./useWorkspaceLoad";

interface Members {
  members: MemberView[];
  loading: boolean;
  error: string;
  reload: () => Promise<void>;
}

const MembersContext = createContext<Members>({ members: [], loading: false, error: "", reload: async () => {} });

/** Loads the members once for every screen that names somebody. Only admins of the workspace may see them all. */
export function MembersProvider({ children }: { children: ReactNode }) {
  const { workspace, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const [members, setMembers] = useState<MemberView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/members", { params: { path: { ws: workspace } } });
      if (isCurrent()) setMembers(requireData(result, "Could not load members").items);
    },
    [api, workspace],
  );
  const { loading, error, reload } = useWorkspaceLoad(!!api && isWorkspaceAdmin, read);
  const value = useMemo(() => ({ members, loading, error, reload }), [members, loading, error, reload]);
  return <MembersContext.Provider value={value}>{children}</MembersContext.Provider>;
}

export function useMembers(): Members {
  return useContext(MembersContext);
}

/** What to call a member: their name, else their address. Somebody who was added but has not signed in has neither. */
export function memberName(member: Pick<MemberView, "name" | "email">): string {
  return member.name || member.email || "Has not signed in yet";
}

/** Says whom a record names, instead of their ID. */
export function usePeople() {
  const { serverMe } = useAuth();
  const { members } = useMembers();
  const myself = serverMe?.subject;
  return useMemo(() => {
    /** `null` when the person on the screen cannot know who it is. */
    const nameOf = (subject: string): string | null => {
      if (subject === myself) return "You";
      if (subject === "erased") return "An erased person";
      const member = members.find((m) => m.subject === subject);
      return member?.name || member?.email || null;
    };
    /** The same inside a sentence: "by you", "by Ana Admin". */
    const byWhom = (subject: string): string => {
      if (subject === myself) return "by you";
      if (subject === "erased") return "by an erased person";
      return `by ${nameOf(subject) ?? "another member"}`;
    };
    return { nameOf, byWhom };
  }, [members, myself]);
}
