import { useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select } from "@/src/design";
import type { Connection } from "@/src/lib/api";

/** A folder of a volume in a connected system. */
export interface VolumeFolder {
  connectionId: string;
  volume: string;
  path: string;
}

/** Asks which volume of a connected system to read into a collection. */
export function ImportVolumeDialog({
  connections,
  open,
  onOpenChange,
  onImport,
}: {
  connections: Connection[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onImport: (folder: VolumeFolder) => Promise<void>;
}) {
  const [chosenId, setChosenId] = useState("");
  const [volume, setVolume] = useState("");
  const [path, setPath] = useState("/");
  const connection = connections.find((c) => c.id === chosenId) ?? connections[0];

  const handleImport = (e: React.FormEvent) => {
    e.preventDefault();
    if (!connection || !volume.trim()) return;
    onOpenChange(false);
    void onImport({
      connectionId: connection.id,
      volume: volume.trim(),
      path: path.trim().replace(/^\/+/, ""),
    });
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Import a volume">
        <form onSubmit={handleImport} className="space-y-4">
          <p className="text-xs text-muted">
            Reads PDF, Office, OpenDocument, HTML, CSV, JSON, images, and text (up to 2000 files). Large imports may
            take a few minutes.
          </p>
          {connections.length > 1 && (
            <div className="space-y-1.5">
              <span className="block text-xs font-medium text-foreground">Connection</span>
              <Select
                aria-label="Connection"
                value={connection?.id ?? ""}
                onValueChange={setChosenId}
                options={connections.map((c) => ({ value: c.id, label: c.name }))}
              />
            </div>
          )}
          <label className="block space-y-1.5">
            <span className="block text-xs font-medium text-foreground">Volume ID</span>
            <Input value={volume} onChange={(e) => setVolume(e.target.value)} placeholder="Volume securable ID" required />
          </label>
          <label className="block space-y-1.5">
            <span className="block text-xs font-medium text-foreground">Folder path</span>
            <Input value={path} onChange={(e) => setPath(e.target.value)} placeholder="/" />
          </label>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!volume.trim()}>
              Import
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
