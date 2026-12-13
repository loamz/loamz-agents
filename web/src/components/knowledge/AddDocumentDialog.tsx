import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Textarea, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface AddDocumentProps {
  collectionId: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  reload: () => Promise<void>;
}
export function AddDocumentDialog({ collectionId, open, onOpenChange, reload }: AddDocumentProps) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [docSource, setDocSource] = useState("");
  const [docText, setDocText] = useState("");
  const [adding, setAdding] = useState(false);
  const handleAddDoc = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !docSource.trim() || !docText.trim()) return;
    setAdding(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/documents", {
        params: { path: { ws: workspace, id: collectionId } },
        body: { source: docSource.trim(), text: docText },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add document"));
        return;
      }
      toast.success("Document indexed");
      setDocSource("");
      setDocText("");
      onOpenChange(false);
      await reload();
    } finally {
      setAdding(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Add document">
        <form onSubmit={handleAddDoc} className="space-y-4">
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Source name</label>
            <Input
              value={docSource}
              onChange={(e) => setDocSource(e.target.value)}
              placeholder="e.g. handbook.md"
              required
            />
          </div>
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Text</label>
            <Textarea
              value={docText}
              onChange={(e) => setDocText(e.target.value)}
              rows={8}
              placeholder="Paste document text…"
              required
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={adding || !docSource.trim() || !docText.trim()}>
              {adding ? "Indexing…" : "Index document"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
