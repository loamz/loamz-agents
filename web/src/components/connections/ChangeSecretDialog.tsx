import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, toast } from "@/src/design";
import { formatProblem, type Connection, type ConnectionKind } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { SecretField } from "./SecretField";

/** Gives a connection another secret, or takes away the one it has. */
export function ChangeSecretDialog({
  connection,
  kind,
  onClose,
  onChanged,
}: {
  connection: Connection;
  kind: ConnectionKind;
  onClose: () => void;
  onChanged: () => Promise<void>;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [secret, setSecret] = useState("");
  const [saving, setSaving] = useState(false);

  /** An empty secret takes away the one it has. */
  const save = async (next: string) => {
    if (!api) return;
    setSaving(true);
    try {
      const res = await api.PATCH("/api/v1/workspaces/{ws}/connections/{id}", {
        params: { path: { ws: workspace, id: connection.id } },
        body: { secret: next },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not change the secret"));
        return;
      }
      toast.success(next ? "Secret saved" : "Secret removed");
      onClose();
      await onChanged();
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent title={`${kind.secret_label} · ${connection.name}`}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void save(secret.trim());
          }}
          className="space-y-4"
        >
          <SecretField label={kind.secret_label} hint={kind.secret_hint} value={secret} onChange={setSecret} />
          <DialogFooter>
            {connection.has_secret && (
              <Button type="button" variant="danger" disabled={saving} onClick={() => void save("")}>
                Remove it
              </Button>
            )}
            <Button type="button" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={saving || !secret.trim()}>
              {saving ? "Saving…" : "Save"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
