"use client";

import { useCallback, useEffect, useState } from "react";
import { Download, Loader2, Plus, X } from "lucide-react";
import { Button, FilePicker, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

interface Entry {
  path: string;
  size: number;
}

function sizeOf(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** The conversation's folder: what the person attaches is there for the agent's Python, and what that writes is here to take. */
export function useConversationFiles({
  threadId,
  ensureThread,
  revision,
}: {
  threadId: string | null;
  /** The conversation to attach to, making one if there is none yet. */
  ensureThread: () => Promise<string | null>;
  /** Changes when an answer is finished, which may have written files. */
  revision: number;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [files, setFiles] = useState<Entry[]>([]);
  const [uploading, setUploading] = useState(false);

  const load = useCallback(
    async (thread: string | null) => {
      if (!api || !thread) {
        setFiles([]);
        return;
      }
      const res = await api.GET("/api/v1/workspaces/{ws}/files/{volume}", {
        params: { path: { ws: workspace, volume: `chat-${thread}` } },
      });
      // No folder yet is no files.
      setFiles(res.data?.items ?? []);
    },
    [api, workspace],
  );

  useEffect(() => {
    if (!api || !threadId) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/files/{volume}", {
        params: { path: { ws: workspace, volume: `chat-${threadId}` } },
      });
      if (!cancelled) setFiles(res.data?.items ?? []);
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, threadId, revision]);

  const displayedFiles = threadId ? files : [];

  const attach = async (picked: File[]) => {
    if (!api) return;
    setUploading(true);
    try {
      const thread = await ensureThread();
      if (!thread) return;
      for (const file of picked) {
        const res = await api.PUT("/api/v1/workspaces/{ws}/files/{volume}/{path}", {
          params: { path: { ws: workspace, volume: `chat-${thread}`, path: file.name } },
          // The bytes are sent as they are; the typed body is only a placeholder for them.
          body: "",
          bodySerializer: () => file,
          headers: { "Content-Type": "application/octet-stream" },
        });
        if (res.error) toast.error(formatProblem(res.error, `Could not attach ${file.name}`));
      }
      await load(thread);
    } finally {
      setUploading(false);
    }
  };

  const where = (path: string) => ({ params: { path: { ws: workspace, volume: `chat-${threadId}`, path } } });

  const download = async (path: string) => {
    if (!api || !threadId) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/files/{volume}/{path}", { ...where(path), parseAs: "blob" });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not download"));
      return;
    }
    // The server sends every file as a download, never as a page of this site; so does this link.
    const url = URL.createObjectURL(res.data as unknown as Blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = path.split("/").pop() ?? "file";
    link.click();
    URL.revokeObjectURL(url);
  };

  const remove = async (path: string) => {
    if (!api || !threadId) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/files/{volume}/{path}", where(path));
    if (res.error) toast.error(formatProblem(res.error, "Could not delete"));
    await load(threadId);
  };

  return { files: displayedFiles, uploading, attach, download, remove };
}

type Folder = ReturnType<typeof useConversationFiles>;

/** The round "+" of the message box. */
export function AttachButton({ folder }: { folder: Folder }) {
  return (
    <FilePicker
      variant="ghost"
      aria-label="Attach file"
      disabled={folder.uploading}
      onFiles={(picked) => void folder.attach(picked)}
      className="size-9 shrink-0 rounded-full bg-card-hover px-0 text-muted"
    >
      {folder.uploading ? <Loader2 className="animate-spin" /> : <Plus />}
    </FilePicker>
  );
}

export function FileChips({ folder }: { folder: Folder }) {
  if (folder.files.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-1.5 pb-1 pt-1">
      {folder.files.map((f) => (
        <span key={f.path} className="flex h-8 items-center gap-1 rounded-md border border-border bg-card pl-2 text-xs">
          <span className="max-w-48 truncate font-mono text-foreground">{f.path}</span>
          <span className="text-2xs text-muted">{sizeOf(f.size)}</span>
          <Button size="sm" variant="ghost" onClick={() => void folder.download(f.path)} aria-label={`Download ${f.path}`}>
            <Download />
          </Button>
          <Button size="sm" variant="ghost" onClick={() => void folder.remove(f.path)} aria-label={`Delete ${f.path}`}>
            <X />
          </Button>
        </span>
      ))}
    </div>
  );
}
