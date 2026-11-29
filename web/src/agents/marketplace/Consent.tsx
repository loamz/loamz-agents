import { Button, Dialog, DialogContent, DialogFooter, Segmented } from "../../design";
import type { Choice, Listing, Permissions } from "./api";

const choices: { value: Choice; label: string }[] = [{ value: "allow", label: "Allow" }, { value: "ask", label: "Ask" }, { value: "block", label: "Block" }];

/** What a person agrees to before something is added, or changes later: one choice per kind of action, who sees their text, and what happens next. */
export function Consent({ item, permissions, onChange, existing, busy, onCancel, onConfirm }: {
  item: Listing | null; permissions: Permissions; onChange: (value: Permissions) => void; existing: boolean; busy: boolean; onCancel: () => void; onConfirm: () => void;
}) {
  const connect = item?.kind === "Connector" && !existing;
  const nothing = !!item && item.permissions.length > 0 && item.permissions.every((p) => (permissions[p.group] ?? p.default) === "block");
  return (
    <Dialog open={!!item} onOpenChange={(open) => { if (!open) onCancel(); }}>
      <DialogContent title={existing ? `Manage ${item?.name}` : `Add ${item?.name}?`} className="marketplace-dialog max-sm:h-[100dvh] max-sm:max-h-[100dvh] max-sm:w-full max-sm:rounded-none">
        {item && (
          <>
            <p className="text-sm text-muted">Allow: it can do this without asking. Ask each time: it waits for your yes. Block: it cannot do this.</p>
            {item.trust === "community" && <p className="mt-3 text-sm text-warning">This is from the community. Review what it can do before adding it.</p>}
            <div className="mt-4 grid gap-4">
              {item.permissions.map((p) => (
                <div key={p.group} className="grid gap-2">
                  <div className="flex justify-between gap-2 text-sm"><span>{p.label}</span><span className="text-xs capitalize text-muted">{p.group}</span></div>
                  <Segmented<Choice> label={p.label} value={permissions[p.group] ?? p.default} onChange={(value) => onChange({ ...permissions, [p.group]: value })} options={choices} />
                </div>
              ))}
            </div>
            <p className="mt-4 text-sm">Who sees your text: {item.dataSeenBy.join(", ")}</p>
            {connect && <p className="mt-2 text-sm text-muted">You will sign in on {item.publisher}'s own page. Loamz never sees your password.</p>}
            <DialogFooter className="sticky bottom-0 bg-card py-2">
              <Button onClick={onCancel}>Cancel</Button>
              <Button variant="primary" disabled={busy} onClick={onConfirm}>{existing ? "Save" : nothing ? "Add without access" : connect ? `Connect ${item.name}` : "Add"}</Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
