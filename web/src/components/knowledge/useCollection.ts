import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { confirmAction, toast } from "@/src/design";
import { formatProblem, type CollectionView, type DocumentView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useCollectionImport } from "./useCollectionImport";

export function useCollection(collectionId: string) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const { collection, docs, loading, error, reload } = useCollectionData(collectionId);
  const { removeFile, ...imports } = useCollectionImport(collectionId, reload);
  const deleteDocument = async (doc: DocumentView) => {
    if (!api) return;
    const ok = await confirmAction({
      title: `Remove "${doc.source}"?`,
      description: "This removes the document and its indexed passages from the collection.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/collections/{id}/documents/{doc}", {
      params: { path: { ws: workspace, id: collectionId, doc: doc.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not remove document"));
      return;
    }
    await removeFile(doc.source);
    toast.success("Document removed");
    await reload();
  };

  const deleteCollection = async () => {
    if (!api || !collection) return;
    const ok = await confirmAction({
      title: `Delete collection "${collection.name}"?`,
      description: "All documents and indexed passages in this collection will be removed.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    await Promise.all(docs.map((d) => removeFile(d.source)));
    const res = await api.DELETE("/api/v1/workspaces/{ws}/collections/{id}", {
      params: { path: { ws: workspace, id: collectionId } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not delete collection"));
      return;
    }
    toast.success("Collection deleted");
    router.replace("/knowledge");
  };

  return { loading, error, reload, collection, docs, deleteDocument, deleteCollection, ...imports };
}

function useCollectionData(collectionId: string) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [collection, setCollection] = useState<CollectionView | null>(null);
  const [docs, setDocs] = useState<DocumentView[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [collections, documents] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/collections/{id}/documents", {
          params: { path: { ws: workspace, id: collectionId } },
        }),
      ]);
      if (!isCurrent()) return;
      const list = requireData(collections, "Could not load collections");
      const docs = requireData(documents, "Could not load documents");
      setCollection(list.find((c) => c.id === collectionId) ?? null);
      setDocs(docs);
    },
    [api, workspace, collectionId],
  );
  const { loading, error, reload } = useWorkspaceLoad(!!api, read);
  return { collection, docs, loading, error, reload };
}
