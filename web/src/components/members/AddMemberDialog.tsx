import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { ROLES, type Role } from "./roles";

export function AddMemberDialog({
  open,
  onOpenChange,
  onAdded,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdded: () => Promise<void>;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Add member">
        <AddMemberForm onClose={() => onOpenChange(false)} onAdded={onAdded} />
      </DialogContent>
    </Dialog>
  );
}

function AddMemberForm({ onClose, onAdded }: { onClose: () => void; onAdded: () => Promise<void> }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [email, setEmail] = useState("");
  const [role, setRole] = useState<Role>("member");
  const [saving, setSaving] = useState(false);

  const invite = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!api) return;
    setSaving(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/invitations", {
        params: { path: { ws: workspace } },
        body: { email: email.trim(), role },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add them"));
        return;
      }
      toast.success(`${email.trim()} can join now`);
      onClose();
      await onAdded();
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={(event) => void invite(event)} className="space-y-4">
      <label className="block space-y-1.5">
        <span className="block text-xs font-medium text-foreground">Email</span>
        <Input
          type="email"
          value={email}
          onChange={(event) => setEmail(event.target.value)}
          placeholder="name@company.com"
          autoFocus
          required
        />
      </label>
      <div className="space-y-1.5">
        <span className="block text-xs font-medium text-foreground">Role</span>
        <Select
          aria-label="Role"
          value={role}
          onValueChange={(value) => setRole(value as Role)}
          options={ROLES.map(({ value, label }) => ({ value, label }))}
        />
        <p className="text-xs text-muted">{ROLES.find((r) => r.value === role)?.may}</p>
      </div>
      <p className="text-xs text-muted">
        They join when they sign in with this address. No email is sent, so tell them yourself.
      </p>
      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" disabled={saving || !email.trim()}>
          {saving ? "Adding…" : "Add member"}
        </Button>
      </DialogFooter>
    </form>
  );
}
