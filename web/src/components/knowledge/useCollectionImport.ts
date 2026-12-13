import { useCallback, useEffect, useState } from "react";
import { toast } from "@/src/design";
import { formatProblem, type ImportJob } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { type VolumeFolder } from "./ImportVolumeDialog";
import { POLL_MS, isImportBusy } from "./state";

export function useCollectionImport(collectionId: string, reload: () => Promise<void>) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const { importing, setImporting, importResult, setImportResult, follow } = useImportProgress(
    collectionId,
    reload,
  );
  /** Without a connection, the volume is one that this server keeps itself. */
  const runImport = async ({
    connectionId,
    volume,
    path,
  }: Omit<VolumeFolder, "connectionId"> & { connectionId?: string }) => {
    if (!api) return null;
    const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/import", {
      params: { path: { ws: workspace, id: collectionId } },
      body: { connection_id: connectionId, volume, path },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Import failed"));
      return null;
    }
    const job = await follow(res.data);
    if (job.state === "failed") toast.error(job.error || "Import failed");
    else toast.success(`${job.indexed} indexed, ${job.unchanged} unchanged`);
    await reload();
    return job;
  };

  const handleImport = async (folder: VolumeFolder) => {
    setImporting(true);
    setImportResult(null);
    try {
      await runImport(folder);
    } finally {
      setImporting(false);
    }
  };

  const { removeFile, handleUpload } = useCollectionFiles(
    collectionId,
    runImport,
    setImporting,
    setImportResult,
  );
  return {
    importing,
    importResult,
    handleImport,
    handleUpload,
    removeFile,
    dismissReport: () => setImportResult(null),
  };
}

function useImportProgress(collectionId: string, reload: () => Promise<void>) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [importing, setImporting] = useState(false);
  const [importResult, setImportResult] = useState<ImportJob | null>(null);
  /** Watches an import until it ends, showing how far it has got. Leaving the page does not stop the import. */
  const follow = useCallback(
    async (started: ImportJob, alive: () => boolean = () => true) => {
      if (!api) return started;
      let job = started;
      setImportResult(job);
      while (isImportBusy(job) && alive()) {
        await new Promise((resolve) => setTimeout(resolve, POLL_MS));
        const res = await api.GET("/api/v1/workspaces/{ws}/collections/{id}/imports/{import}", {
          params: { path: { ws: workspace, id: collectionId, import: job.id } },
        });
        if (!res.data) break;
        job = res.data;
        if (alive()) setImportResult(job);
      }
      return job;
    },
    [api, workspace, collectionId],
  );

  // An import started earlier is still shown when the page is opened again.
  useEffect(() => {
    if (!api) return;
    let alive = true;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/collections/{id}/imports", {
        params: { path: { ws: workspace, id: collectionId } },
      });
      const running = res.data?.find(isImportBusy);
      if (!running || !alive) return;
      setImporting(true);
      await follow(running, () => alive);
      if (alive) {
        setImporting(false);
        await reload();
      }
    })();
    return () => {
      alive = false;
    };
  }, [api, workspace, collectionId, follow, reload]);

  return { importing, setImporting, importResult, setImportResult, follow };
}

function useCollectionFiles(
  collectionId: string,
  runImport: (folder: { volume: string; path: string }) => Promise<ImportJob | null>,
  setImporting: (value: boolean) => void,
  setImportResult: (job: ImportJob | null) => void,
) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  /** Best effort: pasted documents have no file. */
  const removeFile = async (name: string) => {
    await api?.DELETE("/api/v1/workspaces/{ws}/files/{volume}/{path}", {
      params: { path: { ws: workspace, volume: collectionId, path: name } },
    });
  };

  // A passage from a file is shown only while the file exists, so an upload stays as long as its document.
  const handleUpload = async (files: File[]) => {
    if (!api) return;
    setImporting(true);
    setImportResult(null);
    try {
      for (const file of files) {
        const written = await api.PUT("/api/v1/workspaces/{ws}/files/{volume}/{path}", {
          params: { path: { ws: workspace, volume: collectionId, path: file.name } },
          // The bytes are sent as they are; the typed body is only a placeholder for them.
          body: "",
          bodySerializer: () => file,
          headers: { "Content-Type": "application/octet-stream" },
        });
        if (written.error) toast.error(formatProblem(written.error, `Could not upload ${file.name}`));
      }
      // One import over the collection's folder: what has not changed is not read again.
      const job = await runImport({ volume: collectionId, path: "" });
      for (const left of job?.left_out ?? []) await removeFile(left.path);
    } finally {
      setImporting(false);
    }
  };

  return { removeFile, handleUpload };
}
