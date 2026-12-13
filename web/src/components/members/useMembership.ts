import { useCallback, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem, type InvitationView, type MemberView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { memberName, useMembers } from "@/src/lib/people";
import { requireData, useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

/** Who is in the workspace, who was invited, and changing both. */
export function useMembership() {
  const { workspace, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const { members, loading, error: membersError, reload: reloadMembers } = useMembers();
  const [invitations, setInvitations] = useState<InvitationView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/invitations", {
        params: { path: { ws: workspace } },
      });
      if (isCurrent()) setInvitations(requireData(result, "Could not load invitations").items);
    },
    [api, workspace],
  );
  const { error: invitationsError, reload: reloadInvitations } = useWorkspaceLoad(
    !!api && isWorkspaceAdmin,
    read,
  );
  const reload = async () => {
    await Promise.all([reloadMembers(), reloadInvitations()]);
  };

  const settle = async (work: Promise<{ error?: unknown }>, done: string) => {
    const { error } = await work;
    if (error) toast.error(formatProblem(error, "That did not work"));
    else toast.success(done);
    await reload();
  };

  const setRole = async (member: MemberView, role: string) => {
    if (!api) return;
    const params = { path: { ws: workspace, subject: member.subject } };
    await settle(
      api.PUT("/api/v1/workspaces/{ws}/members/{subject}", { params, body: { role } }),
      `Changed the role of ${memberName(member)}`,
    );
  };
  const remove = async (member: MemberView) => {
    if (!api) return;
    const params = { path: { ws: workspace, subject: member.subject } };
    await settle(
      api.DELETE("/api/v1/workspaces/{ws}/members/{subject}", { params }),
      `Removed ${memberName(member)}`,
    );
  };
  const withdraw = async (email: string) => {
    if (!api) return;
    const params = { path: { ws: workspace, email } };
    await settle(
      api.DELETE("/api/v1/workspaces/{ws}/invitations/{email}", { params }),
      `${email} is no longer invited`,
    );
  };

  return {
    members,
    invitations,
    loading,
    error: membersError || invitationsError,
    reload,
    setRole,
    remove,
    withdraw,
  };
}
export type Membership = ReturnType<typeof useMembership>;
