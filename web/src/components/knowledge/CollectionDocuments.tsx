import { BookOpen, Plus, Trash2 } from "lucide-react";
import { Button, DataTable, PageEmpty, type Column } from "@/src/design";
import { type DocumentView } from "@/src/lib/api";
import { lastIndexed } from "./state";

interface DocumentsProps {
  docs: DocumentView[];
  loading: boolean;
  canImport: boolean;
  onAdd: () => void;
  onRemove: (document: DocumentView) => Promise<void>;
}

export function CollectionDocuments({ docs, loading, canImport, onAdd, onRemove }: DocumentsProps) {
  const columns: Column<DocumentView>[] = [
    {
      key: "source",
      header: "Source",
      width: "fill",
      cell: (d) => <span className="font-mono text-xs text-foreground">{d.source}</span>,
    },
    {
      key: "hash",
      header: "Hash",
      cell: (d) => <span className="font-mono text-2xs text-muted">{d.content_hash.slice(0, 12)}</span>,
    },
    {
      key: "created",
      header: "Indexed",
      cell: (d) => <span className="text-xs text-muted">{lastIndexed(d.created_ms)}</span>,
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (d) => (
        <Button
          size="icon-sm"
          variant="ghost"
          onClick={() => void onRemove(d)}
          aria-label={`Remove ${d.source}`}
        >
          <Trash2 className="text-danger" />
        </Button>
      ),
    },
  ];

  return (
    <>
      {loading && docs.length === 0 ? (
        <p className="text-sm text-muted">Loading documents…</p>
      ) : docs.length === 0 ? (
        <PageEmpty
          icon={BookOpen}
          title="No documents indexed yet"
          action={
            <Button variant="primary" onClick={onAdd}>
              <Plus /> Add document
            </Button>
          }
        >
          {canImport ? "Add text, upload files or import a volume." : "Add text or upload files."}
        </PageEmpty>
      ) : (
        <DataTable rows={docs} columns={columns} rowKey={(d) => d.id} />
      )}
    </>
  );
}
