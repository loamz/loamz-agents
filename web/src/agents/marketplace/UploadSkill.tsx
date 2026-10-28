import { FileUp, ShieldCheck, TriangleAlert } from "lucide-react";
import { useRef, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter } from "../../design";
import type { ScanFinding, Skill } from "./api";

/** Add skills from files: a `.md` with a name and description in its header, or a `.zip` / `.skill` holding a SKILL.md. A scan runs first; a refusal says why, file by file. */
export function UploadSkill({ open, onClose, onUpload, onDone }: { open: boolean; onClose: () => void; onUpload: (file: File) => Promise<{ created: Skill[]; findings: ScanFinding[] }>; onDone: (made: Skill[]) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [findings, setFindings] = useState<ScanFinding[]>([]);
  const [problem, setProblem] = useState("");
  const reset = () => { setFile(null); setFindings([]); setProblem(""); };
  const close = () => { if (!busy) { reset(); onClose(); } };
  const pick = (picked: File | undefined) => { if (picked) { setFile(picked); setFindings([]); setProblem(""); } };
  const run = async () => {
    if (!file) return;
    setBusy(true); setFindings([]); setProblem("");
    try {
      const result = await onUpload(file);
      if (result.findings.length > 0) setFindings(result.findings);
      else { onDone(result.created); reset(); onClose(); }
    } catch (e) { setProblem(e instanceof Error && e.message ? e.message : "That did not upload. Try again."); }
    finally { setBusy(false); }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!o) close(); }}>
      <DialogContent title="Upload a skill" className="max-w-xl">
        <p className="text-sm text-muted">Add a skill to your account. A security scan runs when you upload.</p>
        <input ref={input} type="file" hidden accept=".md,.zip,.skill" onChange={(e) => pick(e.target.files?.[0])} />
        <button
          type="button"
          onClick={() => input.current?.click()}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => { e.preventDefault(); pick(e.dataTransfer.files?.[0]); }}
          className="mt-4 flex w-full cursor-pointer flex-col items-center gap-2 rounded-2xl bg-background px-6 py-10 text-center transition-colors hover:bg-card-hover"
        >
          <FileUp className="icon-free size-6 text-muted" aria-hidden />
          <span className="text-sm text-foreground">{file ? file.name : "Drop a skill file here, or browse"}</span>
        </button>
        <ul className="mt-3 list-disc space-y-1 pl-5 text-xs text-muted">
          <li>A .md file must start with a header that has the skill's name and description (YAML).</li>
          <li>A .zip or .skill file must include a SKILL.md. Other files in it must be text: scripts and programs are refused.</li>
        </ul>
        <div className="mt-4 flex items-center gap-2 rounded-xl bg-background px-4 py-3 text-sm">
          <ShieldCheck className="icon-free size-4 text-muted" aria-hidden /> Security scan <span className="ml-auto text-xs text-muted">Runs when you upload</span>
        </div>
        {findings.length > 0 && (
          <div role="alert" className="mt-4 rounded-xl bg-danger/10 px-4 py-3 text-sm">
            <p className="flex items-center gap-2 font-medium text-danger"><TriangleAlert className="icon-free size-4" aria-hidden /> Nothing was added</p>
            <ul className="mt-2 space-y-1 text-xs text-foreground">{findings.map((f, i) => <li key={i}><span className="font-mono">{f.file}</span> {f.problem}</li>)}</ul>
          </div>
        )}
        {problem && <p role="alert" className="mt-4 text-sm text-danger">{problem}</p>}
        <DialogFooter>
          <Button onClick={close} disabled={busy}>Cancel</Button>
          <Button variant="primary" disabled={!file || busy} onClick={() => void run()}>{busy ? "Scanning…" : "Upload"}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
