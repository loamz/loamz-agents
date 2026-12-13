import { useRouter } from "@/src/lib/router";
import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Textarea, toast } from "@/src/design";
import { formatProblem, type WorkflowDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function useRunWorkflowDialog(detail: WorkflowDetail | null) {
  const [runOpen, setRunOpen] = useState(false);
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [runInputJson, setRunInputJson] = useState('{\n  "task": ""\n}');
  const [startingRun, setStartingRun] = useState(false);

  const handleStartRun = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !detail) return;
    let parsedInput: unknown;
    try {
      parsedInput = runInputJson.trim() ? JSON.parse(runInputJson) : {};
    } catch {
      toast.error("Input must be valid JSON");
      return;
    }
    setStartingRun(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/workflows/{id}/runs", {
        params: { path: { ws: workspace, id: detail.id } },
        body: { input: parsedInput },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not start run"));
        return;
      }
      setRunOpen(false);
      router.push(
        `/workflows?id=${encodeURIComponent(detail.id)}&tab=runs&run=${encodeURIComponent(res.data.id)}`,
      );
    } finally {
      setStartingRun(false);
    }
  };

  return { runOpen, setRunOpen, runInputJson, setRunInputJson, startingRun, handleStartRun };
}
export function RunWorkflowDialog({
  detail,
  dialog,
}: {
  detail: WorkflowDetail;
  dialog: ReturnType<typeof useRunWorkflowDialog>;
}) {
  const { runOpen, setRunOpen, runInputJson, setRunInputJson, startingRun, handleStartRun } = dialog;
  return (
    <Dialog open={runOpen} onOpenChange={setRunOpen}>
      <DialogContent title={`Run ${detail.name}`}>
        <form onSubmit={handleStartRun} className="space-y-4">
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Input (JSON)</label>
            <Textarea
              value={runInputJson}
              onChange={(e) => setRunInputJson(e.target.value)}
              rows={5}
              className="font-mono text-xs"
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setRunOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={startingRun}>
              {startingRun ? "Starting…" : "Run"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
