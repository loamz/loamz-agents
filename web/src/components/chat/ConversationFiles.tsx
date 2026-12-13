import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useState } from "react";
import { Download, Paperclip, Plus, X } from "lucide-react";
import { Button, FilePicker, toast } from "@/src/design";
import { formatProblem } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

/** The most files one message takes (the server's limit). */
const MAX_PICKED = 8;

interface Entry {
  path: string;
  size: number;
}

function sizeOf(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** A name no file of the folder has: `photo.png`, then `photo-2.png`, so an earlier message keeps showing what it was sent with. */
export function freeName(name: string, taken: ReadonlySet<string>): string {
  const dot = name.lastIndexOf(".");
  const [stem, end] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  let free = name;
  for (let n = 2; taken.has(free); n += 1) free = `${stem}-${n}${end}`;
  return free;
}

/** The conversation's folder: what the person sends is kept there, and what the agent's Python writes is there to take. */
export function useConversationFiles({
  threadId,
  revision,
}: {
  threadId: string | null;
  /** Changes when an answer is finished, which may have written files. */
  revision: number;
}) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [files, setFiles] = useState<Entry[]>([]);

  const load = useCallback(
    async (thread: string) => {
      if (!api) return [];
      const res = await api.GET("/api/v1/workspaces/{ws}/files/{volume}", {
        params: { path: { ws: workspace, volume: `chat-${thread}` } },
      });
      // No folder yet is no files.
      return res.response.status === 404 ? [] : requireData(res, "Could not load files").items;
    },
    [api, workspace],
  );

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!threadId) return;
      const next = await load(threadId);
      if (isCurrent()) setFiles(next);
    },
    [load, threadId],
  );
  const { error, reload } = useWorkspaceLoad(!!api && !!threadId, read, revision);
  const displayedFiles = threadId ? files : [];

  /** Puts the files of a message in the folder; the names they got, or `null` when one could not be put there. */
  const upload = async (thread: string, picked: File[]): Promise<string[] | null> => {
    if (!api) return null;
    const existing = await load(thread).catch((reason) => {
      toast.error(formatProblem(reason, "Could not check file names"));
      return null;
    });
    if (!existing) return null;
    const taken = new Set(existing.map((file) => file.path));
    const names: string[] = [];
    for (const file of picked) {
      const path = freeName(file.name, taken);
      const res = await api.PUT("/api/v1/workspaces/{ws}/files/{volume}/{path}", {
        params: { path: { ws: workspace, volume: `chat-${thread}`, path } },
        // The bytes are sent as they are; the typed body is only a placeholder for them.
        body: "",
        bodySerializer: () => file,
        headers: { "Content-Type": "application/octet-stream" },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, `Could not attach ${file.name}`));
        return null;
      }
      taken.add(path);
      names.push(path);
    }
    return names;
  };

  const where = (path: string) => ({ params: { path: { ws: workspace, volume: `chat-${threadId}`, path } } });

  const download = async (path: string) => {
    if (!api || !threadId) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/files/{volume}/{path}", {
      ...where(path),
      parseAs: "blob",
    });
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
    await reload();
  };

  return { files: displayedFiles, error, reload, upload, download, remove };
}

type Folder = ReturnType<typeof useConversationFiles>;

/** The round "+" of the message box. */
export function AttachButton({ onFiles }: { onFiles: (picked: File[]) => void }) {
  return (
    <FilePicker
      variant="ghost"
      aria-label="Attach file"
      onFiles={onFiles}
      className="size-9 shrink-0 rounded-full bg-card-hover px-0 text-muted"
    >
      <Plus />
    </FilePicker>
  );
}

/** `picked` with `more` added, up to what a message takes. */
export function addPicked(picked: File[], more: File[]): File[] {
  if (picked.length + more.length > MAX_PICKED) toast.error(`A message takes at most ${MAX_PICKED} files`);
  return [...picked, ...more].slice(0, MAX_PICKED);
}

/** What goes with the next message. */
export function PickedChips({ files, onRemove }: { files: File[]; onRemove: (index: number) => void }) {
  if (files.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-1.5 pb-1 pt-1">
      {files.map((f, i) => (
        <span
          key={`${f.name}-${i}`}
          className="flex h-8 items-center gap-1 rounded-md border border-border bg-card pl-2 text-xs"
        >
          <span className="max-w-48 truncate text-foreground">{f.name}</span>
          <span className="text-2xs text-muted">{sizeOf(f.size)}</span>
          <Button size="sm" variant="ghost" onClick={() => onRemove(i)} aria-label={`Remove ${f.name}`}>
            <X />
          </Button>
        </span>
      ))}
    </div>
  );
}

/** The files a message was sent with; a press takes a copy. */
export function SentFiles({ paths, onOpen }: { paths: string[]; onOpen: (path: string) => void }) {
  if (paths.length === 0) return null;
  return (
    <div className="mb-1 flex max-w-[85%] flex-wrap justify-end gap-1.5">
      {paths.map((path) => (
        <button
          key={path}
          type="button"
          onClick={() => onOpen(path)}
          className="loamz-press flex h-7 cursor-pointer items-center gap-1.5 rounded-md border border-border bg-card px-2 text-xs text-foreground"
        >
          <Paperclip className="size-3.5 text-muted" />
          <span className="max-w-48 truncate">{path}</span>
        </button>
      ))}
    </div>
  );
}

export function FileChips({ folder }: { folder: Folder }) {
  if (folder.error) return <LoadError message={folder.error} retry={folder.reload} />;
  if (folder.files.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-1.5 pb-1 pt-1">
      {folder.files.map((f) => (
        <span
          key={f.path}
          className="flex h-8 items-center gap-1 rounded-md border border-border bg-card pl-2 text-xs"
        >
          <span className="max-w-48 truncate font-mono text-foreground">{f.path}</span>
          <span className="text-2xs text-muted">{sizeOf(f.size)}</span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void folder.download(f.path)}
            aria-label={`Download ${f.path}`}
          >
            <Download />
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void folder.remove(f.path)}
            aria-label={`Delete ${f.path}`}
          >
            <X />
          </Button>
        </span>
      ))}
    </div>
  );
}
