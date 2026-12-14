import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/src/design";
import { formatProblem, type ConnectionKind } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { SecretField } from "./SecretField";

/** What is known before asking: the Marketplace knows a service's name and address. */
export interface ConnectionDraft {
  title: string;
  kind: string;
  name: string;
  address: string;
}

/** Asks for what a connection needs, in the words of its kind. */
export function AddConnectionDialog({
  kinds,
  draft,
  open,
  onOpenChange,
  onAdded,
}: {
  kinds: ConnectionKind[];
  draft?: ConnectionDraft;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdded: () => Promise<void>;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title={draft ? `Connect ${draft.title}` : "Add connector"}>
        <AddConnectionForm kinds={kinds} draft={draft} onClose={() => onOpenChange(false)} onAdded={onAdded} />
      </DialogContent>
    </Dialog>
  );
}

function AddConnectionForm({
  kinds,
  draft,
  onClose,
  onAdded,
}: {
  kinds: ConnectionKind[];
  draft?: ConnectionDraft;
  onClose: () => void;
  onAdded: () => Promise<void>;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [kindId, setKindId] = useState(draft?.kind ?? kinds[0]?.kind ?? "");
  const [name, setName] = useState(draft?.name ?? "");
  const [address, setAddress] = useState(draft?.address ?? "");
  const [secret, setSecret] = useState("");
  const [adding, setAdding] = useState(false);

  const kind = kinds.find((k) => k.kind === kindId) ?? kinds[0];
  if (!kind) return null;
  const complete = Boolean(address.trim()) && (kind.one_per_workspace || Boolean(name.trim()));

  const chooseKind = (next: string) => {
    setKindId(next);
    setAddress("");
    setSecret(""); // Made for the other system: it must not be sent to this one
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !complete) return;
    setAdding(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/connections", {
        params: { path: { ws: workspace } },
        body: {
          kind: kind.kind,
          name: kind.one_per_workspace ? null : name.trim(),
          address: address.trim(),
          secret: secret.trim() || null,
        },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add the connector"));
        return;
      }
      toast.success("Connector added");
      onClose();
      await onAdded();
    } finally {
      setAdding(false);
    }
  };

  return (
    <form onSubmit={handleAdd} className="space-y-4">
      {!draft && kinds.length > 1 && (
        <div className="space-y-1.5">
          <span className="block text-xs font-medium text-foreground">Connect to</span>
          <Select
            aria-label="Connect to"
            value={kind.kind}
            onValueChange={chooseKind}
            options={kinds.map((k) => ({ value: k.kind, label: k.title }))}
          />
        </div>
      )}
      {!kind.one_per_workspace && (
        <label className="block space-y-1.5">
          <span className="block text-xs font-medium text-foreground">Name</span>
          <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. github" required />
        </label>
      )}
      <label className="block space-y-1.5">
        <span className="block text-xs font-medium text-foreground">{kind.address_label}</span>
        <Input value={address} onChange={(e) => setAddress(e.target.value)} placeholder={kind.address_hint} required />
      </label>
      <SecretField label={`${kind.secret_label} (optional)`} hint={kind.secret_hint} value={secret} onChange={setSecret} />
      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" disabled={adding || !complete}>
          {adding ? "Adding…" : draft ? "Connect" : "Add connector"}
        </Button>
      </DialogFooter>
    </form>
  );
}
