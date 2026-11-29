import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Textarea } from "../../design";
import type { Skill, SkillDraft } from "./api";

const BLANK: SkillDraft = { name: "", description: "", instructions: "" };
const field = "border-transparent bg-background font-normal";

/** Write a skill by hand: what it is called, when to use it, and the steps. The same three things a SKILL.md holds. */
export function SkillForm({ open, skill, onClose, onSave }: { open: boolean; skill?: Skill | null; onClose: () => void; onSave: (draft: SkillDraft) => Promise<void> }) {
  const [draft, setDraft] = useState<SkillDraft>(BLANK);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    if (open) { setDraft(skill ? { name: skill.name, description: skill.description, instructions: skill.instructions } : BLANK); setProblem(""); }
  }, [open, skill]);
  const ready = draft.name.trim() && draft.description.trim() && draft.instructions.trim();
  const save = async () => {
    setBusy(true); setProblem("");
    try { await onSave({ name: draft.name.trim(), description: draft.description.trim(), instructions: draft.instructions.trim() }); onClose(); }
    catch (e) { setProblem(e instanceof Error && e.message ? e.message : "That did not save. Try again."); }
    finally { setBusy(false); }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <DialogContent title={skill ? "Edit skill" : "Create a skill"} className="max-w-xl">
        <div className="space-y-4">
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Skill name</span>
            <Input className={field} value={draft.name} maxLength={64} autoFocus placeholder="e.g. Weekly status report" onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Description</span>
            <Textarea className={field} rows={3} value={draft.description} maxLength={1024} placeholder="e.g. Generate weekly status reports from recent work. Use when asked for updates or progress summaries." onChange={(e) => setDraft({ ...draft, description: e.target.value })} />
            <span className="block text-xs text-muted">The assistant always sees this line. It decides from it when to use the skill.</span>
          </label>
          <label className="block space-y-1">
            <span className="text-xs font-medium text-muted">Instructions</span>
            <Textarea className={`${field} font-mono text-[13px]`} rows={10} value={draft.instructions} maxLength={20000} placeholder="e.g. Summarize my recent work in three sections: wins, blockers and next steps. Keep the tone professional but not stiff." onChange={(e) => setDraft({ ...draft, instructions: e.target.value })} />
            <span className="block text-xs text-muted">Loaded only when the skill is used, so long instructions cost nothing the rest of the time.</span>
          </label>
          {problem && <p role="alert" className="text-sm text-danger">{problem}</p>}
        </div>
        <DialogFooter>
          <Button onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" disabled={!ready || busy} onClick={() => void save()}>{busy ? "Saving…" : skill ? "Save" : "Create"}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
