import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { BookOpen, Plus } from "lucide-react";
import {
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Page,
  PageEmpty,
  toast,
  type Column,
} from "@/src/design";
import { formatProblem, formatTime, type CollectionView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { CollectionDetailView } from "./CollectionDetailView";

export function KnowledgeWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("id");

  const list = useCollectionList(selectedId);
  const { collections, loading, load, loadError, setCreateOpen } = list;
  if (selectedId) {
    return <CollectionDetailView collectionId={selectedId} />;
  }

  return (
    <Page
      title="Knowledge"
      subtitle="Collections of indexed documents shared with workspace agents."
      actions={
        <Button variant="primary" onClick={() => setCreateOpen(true)}>
          <Plus />
          <span>Create</span>
        </Button>
      }
    >
      {loadError ? (
        <LoadError message={loadError} retry={load} />
      ) : loading && collections.length === 0 ? (
        <p className="text-sm text-muted">Loading collections…</p>
      ) : collections.length === 0 ? (
        <PageEmpty
          icon={BookOpen}
          title="No knowledge collections yet"
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              <Plus /> Create collection
            </Button>
          }
        >
          Create a collection to index documents and share them with agents.
        </PageEmpty>
      ) : (
        <DataTable
          rows={collections}
          columns={columns}
          rowKey={(collection) => collection.id}
          onOpen={(collection) => router.push(`/knowledge?id=${encodeURIComponent(collection.id)}`)}
        />
      )}

      <CreateCollectionDialog list={list} />
    </Page>
  );
}

const columns: Column<CollectionView>[] = [
  {
    key: "name",
    header: "Name",
    width: "fill",
    cell: (collection) => (
      <div className="flex items-center gap-2 font-medium text-foreground">
        <BookOpen className="text-muted" />
        <span>{collection.name}</span>
      </div>
    ),
  },
  {
    key: "id",
    header: "ID",
    cell: (collection) => <span className="font-mono text-2xs text-muted">{collection.id}</span>,
  },
  {
    key: "created",
    header: "Created",
    cell: (collection) => <span className="text-xs text-muted">{formatTime(collection.created_ms)}</span>,
  },
];

function CreateCollectionDialog({ list }: { list: ReturnType<typeof useCollectionList> }) {
  const { createOpen, setCreateOpen, name, setName, creating, handleCreate } = list;
  return (
    <Dialog open={createOpen} onOpenChange={setCreateOpen}>
      <DialogContent title="Create collection">
        <form onSubmit={handleCreate} className="space-y-4">
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Name</label>
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="e.g. Product docs"
              required
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setCreateOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={creating || !name.trim()}>
              {creating ? "Creating…" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function useCollectionList(selectedId: string | null) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [collections, setCollections] = useState<CollectionView[]>([]);

  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [creating, setCreating] = useState(false);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } });
      if (isCurrent()) setCollections(requireData(res, "Could not load collections"));
    },
    [api, workspace],
  );
  const { loading, reload: load, error: loadError } = useWorkspaceLoad(!!api && !selectedId, read);
  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !name.trim()) return;
    setCreating(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/collections", {
        params: { path: { ws: workspace } },
        body: { name: name.trim() },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create collection"));
        return;
      }
      toast.success(`Created ${res.data.name}`);
      setName("");
      setCreateOpen(false);
      router.push(`/knowledge?id=${encodeURIComponent(res.data.id)}`);
    } finally {
      setCreating(false);
    }
  };

  return {
    collections,
    loading,
    load,
    loadError,
    createOpen,
    setCreateOpen,
    name,
    setName,
    creating,
    handleCreate,
  };
}
