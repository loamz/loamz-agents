import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input } from "../../design";
import type { CustomDraft } from "./api";

const BLANK: CustomDraft = { name: "", url: "", token: "" };
const field = "border-transparent bg-background font-normal";

/** Add a connector by the address of its MCP server, for a service that is not in the list. */
export function AddConnector({ open, onClose, onAdd }: { open: boolean; onClose: () => void; onAdd: (draft: CustomDraft) => Promise<void> }) {
  const [draft, setDraft] = useState<CustomDraft>(BLANK);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => { if (open) { setDraft(BLANK); setProblem(""); } }, [open]);
  const ready = draft.name.trim() && /^https:\/\/\S+$/i.test(draft.url.trim());
  const add = async () => {
    setBusy(true); setProblem("");
    try { await onAdd({ name: draft.name.trim(), url: draft.url.trim(), token: draft.token?.trim() || undefined }); onClose(); }
    catch (e) { setProblem(e instanceof Error && e.message ? e.message : "That did not work. Try again."); }
    finally { setBusy(false); }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <DialogContent title="Add custom connector" className="max-w-lg">
        <div className="space-y-4">
          <p className="text-sm text-muted">Connect any service that offers an MCP server. Only add servers you trust: it receives what the assistant sends it. Its tools ask before they run.</p>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Name</span>
            <Input className={field} value={draft.name} maxLength={40} autoFocus placeholder="e.g. Team notes" onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Server address</span>
            <Input className={field} type="url" inputMode="url" value={draft.url} maxLength={500} placeholder="https://mcp.example.com/mcp" onChange={(e) => setDraft({ ...draft, url: e.target.value })} />
          </label>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Access token (optional)</span>
            <Input className={field} type="password" autoComplete="off" value={draft.token ?? ""} maxLength={4000} placeholder="Only if the server uses a token instead of a sign-in" onChange={(e) => setDraft({ ...draft, token: e.target.value })} />
            <span className="block text-xs font-normal text-muted">If the server asks you to sign in, leave this empty. You will be taken to its page.</span>
          </label>
          {problem && <p role="alert" className="text-sm text-danger">{problem}</p>}
        </div>
        <DialogFooter>
          <Button onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" disabled={!ready || busy} onClick={() => void add()}>{busy ? "Connecting…" : "Add"}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
