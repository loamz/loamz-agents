import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function useWorkspaceDialog() {
  const { refreshWorkspaces, setWorkspace } = useAuth();
  const api = useAgentsApi();

  const [newWsOpen, setNewWsOpen] = useState(false);
  const [newWsName, setNewWsName] = useState("");
  const [creatingWs, setCreatingWs] = useState(false);

  const handleCreateWorkspace = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !newWsName.trim()) return;
    setCreatingWs(true);
    try {
      const res = await api.POST("/api/v1/workspaces", {
        body: { name: newWsName.trim() },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create workspace"));
        return;
      }
      await refreshWorkspaces();
      setWorkspace(res.data.id);
      setNewWsName("");
      setNewWsOpen(false);
      toast.success(`Created workspace ${res.data.name}`);
    } finally {
      setCreatingWs(false);
    }
  };

  return { newWsOpen, setNewWsOpen, newWsName, setNewWsName, creatingWs, handleCreateWorkspace };
}

export function WorkspaceDialog({ dialog }: { dialog: ReturnType<typeof useWorkspaceDialog> }) {
  const { newWsOpen, setNewWsOpen, newWsName, setNewWsName, creatingWs, handleCreateWorkspace } = dialog;
  return (
    <Dialog open={newWsOpen} onOpenChange={setNewWsOpen}>
      <DialogContent title="New workspace">
        <form onSubmit={handleCreateWorkspace} className="space-y-4">
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Workspace name</label>
            <Input
              value={newWsName}
              onChange={(e) => setNewWsName(e.target.value)}
              placeholder="e.g. Research"
              required
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setNewWsOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={creatingWs || !newWsName.trim()}>
              {creatingWs ? "Creating…" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
