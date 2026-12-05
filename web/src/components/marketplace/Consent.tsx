"use client";

import { Button, Dialog, DialogContent, DialogFooter, Segmented } from "@/src/design";
import type { Listing, PermissionChoice } from "@/src/lib/api";
import { isBlockedAll, mergePermissionChange, type PermissionMap } from "./installLogic";

const choices: { value: PermissionChoice; label: string }[] = [
  { value: "allow", label: "Allow" },
  { value: "ask", label: "Ask" },
  { value: "block", label: "Block" },
];

/** What a person agrees to before something is added, or changes later: one choice per kind of action, who sees their text, and what happens next. */
export function Consent({
  item,
  permissions,
  onChange,
  existing,
  busy,
  onCancel,
  onConfirm,
}: {
  item: Listing | null;
  permissions: PermissionMap;
  onChange: (value: PermissionMap) => void;
  existing: boolean;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const connect = item?.kind === "connector" && !existing;
  const nothing = !!item && isBlockedAll(item, permissions);

  return (
    <Dialog
      open={!!item}
      onOpenChange={(open) => {
        if (!open) onCancel();
      }}
    >
      <DialogContent
        title={existing ? `Manage ${item?.name}` : `Add ${item?.name}?`}
        className="marketplace-dialog max-sm:h-[100dvh] max-sm:max-h-[100dvh] max-sm:w-full max-sm:rounded-none"
      >
        {item && (
          <>
            <p className="text-sm text-muted">
              Allow: it can do this without asking. Ask each time: it waits for your yes. Block: it cannot do this.
            </p>
            {item.trust === "community" && (
              <p className="mt-3 text-sm text-warning">
                This is from the community. Review what it can do before adding it.
              </p>
            )}
            {item.needs && !existing && (
              <p className="mt-3 text-sm text-warning">
                Requires {item.needs} to be connected first.
              </p>
            )}
            <div className="mt-4 grid gap-4">
              {item.permissions.map((p) => (
                <div key={p.group} className="grid gap-2">
                  <div className="flex justify-between gap-2 text-sm">
                    <span>{p.label}</span>
                    <span className="text-xs capitalize text-muted">{p.group}</span>
                  </div>
                  <Segmented<PermissionChoice>
                    label={p.label}
                    value={permissions[p.group] ?? p.default ?? (p.group === "write" || p.group === "delete" ? "ask" : "allow")}
                    onChange={(value) => onChange(mergePermissionChange(permissions, p.group, value))}
                    options={choices}
                  />
                </div>
              ))}
            </div>
            {item.data_seen_by.length > 0 && (
              <p className="mt-4 text-sm">Who sees your text: {item.data_seen_by.join(", ")}</p>
            )}
            <DialogFooter className="sticky bottom-0 bg-card py-2">
              <Button onClick={onCancel}>Cancel</Button>
              <Button variant="primary" disabled={busy} onClick={onConfirm}>
                {existing ? "Save" : nothing ? "Add without access" : connect ? `Connect ${item.name}` : "Add"}
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
