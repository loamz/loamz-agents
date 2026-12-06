"use client";

import { useCallback, useEffect, useState } from "react";
import { Plus, Trash2, Users } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Select,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import { formatProblem, formatTime, type MemberView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function MembersWorkspace() {
  const { workspace, serverMe, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();

  const [members, setMembers] = useState<MemberView[]>([]);
  const [loading, setLoading] = useState(true);
  const [addOpen, setAddOpen] = useState(false);
  const [subject, setSubject] = useState("");
  const [role, setRole] = useState("member");
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/members", {
        params: { path: { ws: workspace } },
      });
      if (res.data) setMembers(res.data.items);
    } finally {
      setLoading(false);
    }
  }, [api, workspace]);

  useEffect(() => {
    if (!api || !serverMe?.standalone || !isWorkspaceAdmin) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/members", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setMembers(res.data.items);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, serverMe?.standalone, isWorkspaceAdmin]);

  if (!serverMe?.standalone || !isWorkspaceAdmin) {
    return (
      <div className="flex h-full flex-col overflow-hidden">
        <header className="flex h-12 shrink-0 items-center border-b border-border px-4">
          <h1 className="text-sm font-semibold text-foreground">Members</h1>
        </header>
        <div className="p-6 text-sm text-muted">
          Workspace membership is managed in standalone mode by workspace admins.
        </div>
      </div>
    );
  }

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !subject.trim()) return;
    setSaving(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/members/{subject}", {
        params: { path: { ws: workspace, subject: subject.trim() } },
        body: { role },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add member"));
        return;
      }
      toast.success("Member updated");
      setSubject("");
      setAddOpen(false);
      await load();
    } finally {
      setSaving(false);
    }
  };

  const handleRemove = async (m: MemberView) => {
    if (!api) return;
    const ok = await confirmAction({
      title: `Remove ${m.subject}?`,
      description: "They will lose access to this workspace.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/members/{subject}", {
      params: { path: { ws: workspace, subject: m.subject } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not remove member"));
      return;
    }
    toast.success("Member removed");
    await load();
  };

  const columns: Column<MemberView>[] = [
    {
      key: "subject",
      header: "Subject",
      width: "fill",
      cell: (m) => <span className="font-mono text-xs text-foreground">{m.subject}</span>,
    },
    {
      key: "role",
      header: "Role",
      cell: (m) => <Badge tone={m.role === "admin" ? "success" : "neutral"}>{m.role}</Badge>,
    },
    {
      key: "added",
      header: "Added",
      cell: (m) => <span className="text-xs text-muted">{formatTime(m.added_ms)}</span>,
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (m) => (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => void handleRemove(m)}
          aria-label={`Remove ${m.subject}`}
        >
          <Trash2 className="text-danger" />
        </Button>
      ),
    },
  ];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex items-center gap-2">
          <Users className="text-muted" />
          <h1 className="text-sm font-semibold text-foreground">Members</h1>
        </div>
        <Button size="sm" onClick={() => setAddOpen(true)}>
          <Plus />
          <span>Add member</span>
        </Button>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        {loading && members.length === 0 ? (
          <p className="text-sm text-muted">Loading members…</p>
        ) : (
          <DataTable rows={members} columns={columns} rowKey={(m) => m.subject} />
        )}
      </div>

      <Dialog open={addOpen} onOpenChange={setAddOpen}>
        <DialogContent title="Add or update member">
          <form onSubmit={handleAdd} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Subject ID</label>
              <Input
                value={subject}
                onChange={(e) => setSubject(e.target.value)}
                placeholder="Paste person's subject ID (from their account menu)"
                className="font-mono"
                required
              />
            </div>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Role</label>
              <Select
                value={role}
                onValueChange={setRole}
                options={[
                  { value: "member", label: "Member" },
                  { value: "admin", label: "Admin" },
                ]}
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setAddOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={saving || !subject.trim()}>
                {saving ? "Saving…" : "Save member"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}
