import { LoadError } from "../LoadError";
import { useRouter } from "@/src/lib/router";
import { useState } from "react";
import { FileUp, FolderInput, Loader2, Plus, Trash2 } from "lucide-react";
import {
  Button,
  DetailBlock,
  DetailRow,
  FilePicker,
  Page,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  WithRail,
} from "@/src/design";
import { formatTime } from "@/src/lib/api";
import { useConnections } from "@/src/lib/connections";
import { usePeople } from "@/src/lib/people";
import { ImportVolumeDialog } from "./ImportVolumeDialog";
import { lastIndexed } from "./state";
import { useCollection } from "./useCollection";
import { ImportDetails, ImportReport } from "./ImportReport";
import { CollectionSearch, useCollectionSearch } from "./CollectionSearch";
import { CollectionDocuments } from "./CollectionDocuments";
import { AddDocumentDialog } from "./AddDocumentDialog";

export function CollectionDetailView({ collectionId }: { collectionId: string }) {
  const router = useRouter();
  const { kinds, connections, error: connectionsError, reload: reloadConnections } = useConnections();
  const withVolumes = connections.filter((c) => kinds.some((k) => k.kind === c.kind && k.has_files));

  const [addOpen, setAddOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);

  const data = useCollection(collectionId);
  const { collection, docs, loading, reload, importResult, handleImport, deleteDocument, dismissReport } = data;
  const canImport = withVolumes.length > 0;
  // Keep the query and results across Radix tab unmounts.
  const search = useCollectionSearch(collectionId);
  if (data.error)
    return (
      <Page title={collection?.name ?? "Collection"} onBack={() => router.push("/knowledge")}>
        <LoadError message={data.error} retry={reload} />
      </Page>
    );
  return (
    <Page
      title={collection?.name ?? "Collection"}
      subtitle={`${docs.length.toLocaleString()} ${docs.length === 1 ? "document" : "documents"}`}
      onBack={() => router.push("/knowledge")}
      actions={
        <CollectionActions
          data={data}
          canImport={canImport}
          onImport={() => setImportOpen(true)}
          onAdd={() => setAddOpen(true)}
        />
      }
    >
      <WithRail rail={<CollectionInfo data={data} collectionId={collectionId} />}>
        <div className="flex flex-col gap-4">
          {connectionsError && <LoadError message={connectionsError} retry={reloadConnections} />}
          {data.importError ? (
            <LoadError message={data.importError} retry={data.retryImport} />
          ) : (
            importResult && <ImportReport job={importResult} onDismiss={dismissReport} />
          )}

          <Tabs defaultValue="documents">
            <TabsList variant="line">
              <TabsTrigger value="documents">Documents</TabsTrigger>
              <TabsTrigger value="search">Search</TabsTrigger>
            </TabsList>

            <TabsContent value="documents" className="pt-3">
              <CollectionDocuments
                docs={docs}
                loading={loading}
                canImport={canImport}
                onAdd={() => setAddOpen(true)}
                onRemove={deleteDocument}
              />
            </TabsContent>

            <TabsContent value="search" className="pt-3">
              <CollectionSearch search={search} />
            </TabsContent>
          </Tabs>
        </div>
      </WithRail>

      <AddDocumentDialog collectionId={collectionId} open={addOpen} onOpenChange={setAddOpen} reload={reload} />

      <ImportVolumeDialog
        connections={withVolumes}
        open={importOpen}
        onOpenChange={setImportOpen}
        onImport={handleImport}
      />
    </Page>
  );
}

function CollectionActions({
  data,
  canImport,
  onImport,
  onAdd,
}: {
  data: ReturnType<typeof useCollection>;
  canImport: boolean;
  onImport: () => void;
  onAdd: () => void;
}) {
  const { importing, handleUpload, deleteCollection } = data;
  return (
    <>
      <FilePicker variant="secondary" disabled={importing} onFiles={(files) => void handleUpload(files)}>
        {importing ? <Loader2 className="animate-spin" /> : <FileUp />}
        <span>{importing ? "Reading…" : "Upload files"}</span>
      </FilePicker>
      {canImport && (
        <Button variant="secondary" disabled={importing} onClick={onImport}>
          <FolderInput />
          <span>Import volume</span>
        </Button>
      )}
      <Button variant="primary" onClick={onAdd}>
        <Plus />
        <span>Add document</span>
      </Button>
      <Button variant="danger" onClick={() => void deleteCollection()} aria-label="Delete collection">
        <Trash2 />
      </Button>
    </>
  );
}

function CollectionInfo({
  data,
  collectionId,
}: {
  data: ReturnType<typeof useCollection>;
  collectionId: string;
}) {
  const { docs, collection, importResult } = data;
  const { nameOf } = usePeople();
  const latestIndexedMs = docs.reduce<number | null>(
    (max, d) => (max === null || d.created_ms > max ? d.created_ms : max),
    null,
  );

  return (
    <>
      <DetailBlock title="Collection">
        <DetailRow label="ID">
          <span className="font-mono text-xs text-muted">{collectionId}</span>
        </DetailRow>
        <DetailRow label="Documents">{docs.length.toLocaleString()}</DetailRow>
        <DetailRow label="Last indexed">{lastIndexed(latestIndexedMs)}</DetailRow>
        <DetailRow label="Created">{formatTime(collection?.created_ms)}</DetailRow>
        {collection?.owner && <DetailRow label="Owner">{nameOf(collection.owner) ?? "Another member"}</DetailRow>}
      </DetailBlock>

      {!data.importError && importResult && <ImportDetails job={importResult} />}
    </>
  );
}
