import { useState } from "react";
import { Copy, Ellipsis, Mail, Plus, UserMinus } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
  Page,
  Select,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import { LoadError } from "@/src/components/LoadError";
import { PersonAvatar } from "@/src/components/PersonAvatar";
import { formatTime, type InvitationView, type MemberView } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";
import { memberName } from "@/src/lib/people";
import { AddMemberDialog } from "./AddMemberDialog";
import { ROLES, roleLabel } from "./roles";
import { useMembership, type Membership } from "./useMembership";

/** A row is somebody in the workspace, or an address that was invited and has not signed in yet. */
type Row =
  { member: MemberView; invitation?: undefined } | { invitation: InvitationView; member?: undefined };

export function MembersWorkspace() {
  const { isWorkspaceAdmin } = useAuth();
  const membership = useMembership();
  const [addOpen, setAddOpen] = useState(false);
  const [filter, setFilter] = useState("");

  if (!isWorkspaceAdmin)
    return (
      <Page title="Members">
        <p className="text-sm text-muted">Members are managed by the admins of the workspace.</p>
      </Page>
    );

  const { members, invitations, loading, error, reload } = membership;
  const query = filter.trim().toLowerCase();
  const matches = (...texts: string[]) => texts.some((text) => text.toLowerCase().includes(query));
  const rows: Row[] = [
    ...members.filter((m) => matches(memberName(m), m.email, m.role)).map((member) => ({ member })),
    ...invitations.filter((i) => matches(i.email, i.role)).map((invitation) => ({ invitation })),
  ];

  return (
    <Page
      title="Members"
      subtitle="Who can use this workspace, and what they may do."
      actions={
        <Button variant="primary" onClick={() => setAddOpen(true)}>
          <Plus /> Add member
        </Button>
      }
    >
      {error ? (
        <LoadError message={error} retry={reload} />
      ) : loading && members.length === 0 ? (
        <p className="text-sm text-muted">Loading members…</p>
      ) : (
        <DataTable
          rows={rows}
          columns={columns(membership)}
          rowKey={(row) => row.member?.subject ?? `invited:${row.invitation?.email}`}
          filter={filter}
          onFilter={setFilter}
          count={countText(members.length, invitations.length)}
          empty="Nobody matches"
          className="[&_tbody_tr]:h-14"
        />
      )}
      <AddMemberDialog open={addOpen} onOpenChange={setAddOpen} onAdded={reload} />
    </Page>
  );
}

function countText(members: number, invited: number): string {
  const people = `${members} ${members === 1 ? "member" : "members"}`;
  return invited > 0 ? `${people}, ${invited} invited` : people;
}

function columns(membership: Membership): Column<Row>[] {
  return [
    {
      key: "name",
      header: "Name",
      cell: (row) =>
        row.member ? <MemberName member={row.member} /> : <InvitedName email={row.invitation.email} />,
    },
    {
      key: "role",
      header: "Role",
      cell: ({ member, invitation }) =>
        member ? (
          <Select
            size="sm"
            className="w-28"
            aria-label={`Role of ${memberName(member)}`}
            value={member.role}
            onValueChange={(role) => void membership.setRole(member, role)}
            options={ROLES.map(({ value, label }) => ({ value, label }))}
          />
        ) : (
          <span className="px-2 text-xs text-muted">{roleLabel(invitation.role)}</span>
        ),
    },
    {
      key: "added",
      header: "Added",
      width: "fill",
      cell: ({ member, invitation }) => (
        <span className="text-xs text-muted">
          {formatTime(member ? member.added_ms : invitation.invited_ms)}
        </span>
      ),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (row) => <RowMenu row={row} membership={membership} />,
    },
  ];
}

function MemberName({ member }: { member: MemberView }) {
  const { serverMe } = useAuth();
  const known = Boolean(member.name || member.email);
  return (
    <span className="flex items-center gap-3">
      <PersonAvatar
        subject={member.subject}
        name={known ? memberName(member) : "?"}
        className="size-8 text-xs"
      />
      <span>
        <span className="flex items-center gap-2">
          <span className={known ? "font-medium text-foreground" : "text-muted"}>{memberName(member)}</span>
          {member.subject === serverMe?.subject && <Badge>You</Badge>}
        </span>
        {known && <span className="block text-xs text-muted">{member.email || "Email not verified"}</span>}
      </span>
    </span>
  );
}

function InvitedName({ email }: { email: string }) {
  return (
    <span className="flex items-center gap-3">
      <span className="flex size-8 shrink-0 items-center justify-center rounded-full border border-dashed border-border-hover text-muted">
        <Mail aria-hidden />
      </span>
      <span>
        <span className="block text-foreground">{email}</span>
        <span className="block text-xs text-muted">Invited, has not signed in yet</span>
      </span>
    </span>
  );
}

function RowMenu({ row: { member, invitation }, membership }: { row: Row; membership: Membership }) {
  const name = member ? memberName(member) : invitation.email;
  const remove = async () => {
    const ok = await confirmAction({
      title: `Remove ${name}?`,
      description: "They lose access to this workspace. What they made stays.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (ok && member) await membership.remove(member);
  };
  const copyId = (subject: string) => {
    void navigator.clipboard?.writeText(subject);
    toast.success("Copied their ID");
  };
  return (
    <Menu>
      <MenuTrigger asChild>
        <Button size="icon-sm" variant="ghost" aria-label={`Actions for ${name}`}>
          <Ellipsis className="text-muted" />
        </Button>
      </MenuTrigger>
      <MenuContent align="end">
        {member ? (
          <>
            <MenuItem onSelect={() => copyId(member.subject)}>
              <Copy /> Copy ID for the API
            </MenuItem>
            <MenuSeparator />
            <MenuItem tone="danger" onSelect={() => void remove()}>
              <UserMinus /> Remove from workspace
            </MenuItem>
          </>
        ) : (
          <MenuItem tone="danger" onSelect={() => void membership.withdraw(invitation.email)}>
            <UserMinus /> Take back the invitation
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}
