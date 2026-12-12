"use client";

import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useState } from "react";
import { BookOpen, FileUp, Loader2, Plus, Search, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  DetailBlock,
  DetailRow,
  Dialog,
  DialogContent,
  DialogFooter,
  FilePicker,
  Input,
  Page,
  PageEmpty,
  Section,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  Textarea,
  WithRail,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import {
  formatProblem,
  formatTime,
  type CollectionView,
  type DocumentView,
  type ImportJob,
  type PassageView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import {
  POLL_MS,
  importStateText,
  incompleteFiles,
  isImportBusy,
  lastIndexed,
  leftOut,
} from "./state";

function ImportStatusMark({ state }: { state: ImportJob["state"] }) {
  if (state === "running") {
    return (
      <Loader2
        className="icon-free size-3.5 shrink-0 animate-spin text-accent"
        role="img"
        aria-label={importStateText[state]}
      />
    );
  }
  const tone = state === "succeeded" ? "bg-success" : "bg-danger";
  return (
    <span
      role="img"
      aria-label={importStateText[state]}
      className={`inline-block size-2.5 shrink-0 rounded-full ${tone}`}
    />
  );
}

function LeftOutList({ job }: { job: ImportJob }) {
  const { count, files, more } = leftOut(job);
  if (!count) return null;
  return (
    <div role="status" className="space-y-1 text-xs">
      <p className="font-medium text-danger">
        {count.toLocaleString()} {count === 1 ? "file was" : "files were"} left out:
      </p>
      <ul className="list-inside list-disc space-y-0.5 text-muted">
        {files.map((f) => (
          <li key={f.path}>
            <span className="font-mono text-foreground">{f.path}</span>: {f.reason}
          </li>
        ))}
        {more > 0 && <li>and {more.toLocaleString()} more</li>}
      </ul>
    </div>
  );
}

function IncompleteList({ job }: { job: ImportJob }) {
  const { count, files, more } = incompleteFiles(job);
  if (!count) return null;
  return (
    <div role="status" className="space-y-1 text-xs">
      <p className="font-medium text-warning">
        {count.toLocaleString()} {count === 1 ? "file has" : "files have"} unread pages:
      </p>
      <ul className="list-inside list-disc space-y-0.5 text-muted">
        {files.map((f) => (
          <li key={f.path}>
            <span className="font-mono text-foreground">{f.path}</span> — unread pages{" "}
            {f.unread_pages.join(", ")}
          </li>
        ))}
        {more > 0 && <li>and {more.toLocaleString()} more</li>}
      </ul>
    </div>
  );
}

function CollectionDetailView({ collectionId }: { collectionId: string }) {
  const router = useRouter();
  const { workspace, serverMe } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const [collection, setCollection] = useState<CollectionView | null>(null);
  const [docs, setDocs] = useState<DocumentView[]>([]);
  const [loading, setLoading] = useState(true);

  const [addOpen, setAddOpen] = useState(false);
  const [docSource, setDocSource] = useState("");
  const [docText, setDocText] = useState("");
  const [adding, setAdding] = useState(false);

  const [importOpen, setImportOpen] = useState(false);
  const [volumeId, setVolumeId] = useState("");
  const [volumePath, setVolumePath] = useState("/");
  const [importing, setImporting] = useState(false);
  const [importResult, setImportResult] = useState<ImportJob | null>(null);

  const [question, setQuestion] = useState("");
  const [searching, setSearching] = useState(false);
  const [passages, setPassages] = useState<PassageView[] | null>(null);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const [cRes, dRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/collections/{id}/documents", {
          params: { path: { ws: workspace, id: collectionId } },
        }),
      ]);
      if (cRes.data) {
        setCollection(cRes.data.find((c) => c.id === collectionId) ?? null);
      }
      if (dRes.data) setDocs(dRes.data);
    } finally {
      setLoading(false);
    }
  }, [api, workspace, collectionId]);

  useEffect(() => {
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const [cRes, dRes] = await Promise.all([
          api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
          api.GET("/api/v1/workspaces/{ws}/collections/{id}/documents", {
            params: { path: { ws: workspace, id: collectionId } },
          }),
        ]);
        if (cancelled) return;
        if (cRes.data) {
          setCollection(cRes.data.find((c) => c.id === collectionId) ?? null);
        }
        if (dRes.data) setDocs(dRes.data);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, collectionId]);

  const handleAddDoc = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !docSource.trim() || !docText.trim()) return;
    setAdding(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/documents", {
        params: { path: { ws: workspace, id: collectionId } },
        body: { source: docSource.trim(), text: docText },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add document"));
        return;
      }
      toast.success("Document indexed");
      setDocSource("");
      setDocText("");
      setAddOpen(false);
      await load();
    } finally {
      setAdding(false);
    }
  };

  /** Watches an import until it ends, showing how far it has got. Leaving the page does not stop the import. */
  const follow = useCallback(
    async (started: ImportJob, alive: () => boolean = () => true) => {
      if (!api) return started;
      let job = started;
      setImportResult(job);
      while (isImportBusy(job) && alive()) {
        await new Promise((r) => setTimeout(r, POLL_MS));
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
        await load();
      }
    })();
    return () => {
      alive = false;
    };
  }, [api, workspace, collectionId, follow, load]);

  const runImport = async (volume: string, path: string) => {
    if (!api) return null;
    const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/import", {
      params: { path: { ws: workspace, id: collectionId } },
      body: { volume, path },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Import failed"));
      return null;
    }
    const job = await follow(res.data);
    if (job.state === "failed") toast.error(job.error || "Import failed");
    else toast.success(`${job.indexed} indexed, ${job.unchanged} unchanged`);
    await load();
    return job;
  };

  const handleImport = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!volumeId.trim()) return;
    setImporting(true);
    setImportResult(null);
    setImportOpen(false);
    try {
      await runImport(volumeId.trim(), volumePath.trim().replace(/^\/+/, ""));
    } finally {
      setImporting(false);
    }
  };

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
      const job = await runImport(collectionId, "");
      for (const left of job?.left_out ?? []) await removeFile(left.path);
    } finally {
      setImporting(false);
    }
  };

  const handleDeleteDoc = async (doc: DocumentView) => {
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
    if (standalone) await removeFile(doc.source);
    toast.success("Document removed");
    await load();
  };

  const handleDeleteCollection = async () => {
    if (!api || !collection) return;
    const ok = await confirmAction({
      title: `Delete collection "${collection.name}"?`,
      description: "All documents and indexed passages in this collection will be removed.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    if (standalone) await Promise.all(docs.map((d) => removeFile(d.source)));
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

  const handleSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !question.trim()) return;
    setSearching(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/search", {
        params: { path: { ws: workspace, id: collectionId } },
        body: { question: question.trim(), limit: 5 },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Search failed"));
        return;
      }
      setPassages(res.data ?? []);
    } finally {
      setSearching(false);
    }
  };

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
      cell: (d) => (
        <span className="font-mono text-2xs text-muted">{d.content_hash.slice(0, 12)}</span>
      ),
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
          onClick={() => void handleDeleteDoc(d)}
          aria-label={`Remove ${d.source}`}
        >
          <Trash2 className="text-danger" />
        </Button>
      ),
    },
  ];

  const latestIndexedMs = docs.reduce<number | null>(
    (max, d) => (max === null || d.created_ms > max ? d.created_ms : max),
    null,
  );

  return (
    <Page
      title={collection?.name ?? "Collection"}
      subtitle={`${docs.length.toLocaleString()} ${docs.length === 1 ? "document" : "documents"}`}
      onBack={() => router.push("/knowledge")}
      actions={
        <>
          {standalone ? (
            <FilePicker
              variant="secondary"
              disabled={importing}
              onFiles={(files) => void handleUpload(files)}
            >
              {importing ? <Loader2 className="animate-spin" /> : <FileUp />}
              <span>{importing ? "Reading…" : "Upload files"}</span>
            </FilePicker>
          ) : (
            <Button variant="secondary" onClick={() => setImportOpen(true)}>
              <FileUp />
              <span>Import volume</span>
            </Button>
          )}
          <Button variant="primary" onClick={() => setAddOpen(true)}>
            <Plus />
            <span>Add document</span>
          </Button>
          <Button
            variant="danger"
            onClick={() => void handleDeleteCollection()}
            aria-label="Delete collection"
          >
            <Trash2 />
          </Button>
        </>
      }
    >
      <WithRail
        rail={
          <>
            <DetailBlock title="Collection">
              <DetailRow label="ID">
                <span className="font-mono text-xs text-muted">{collectionId}</span>
              </DetailRow>
              <DetailRow label="Documents">{docs.length.toLocaleString()}</DetailRow>
              <DetailRow label="Last indexed">{lastIndexed(latestIndexedMs)}</DetailRow>
              <DetailRow label="Created">{formatTime(collection?.created_ms)}</DetailRow>
              {collection?.owner && <DetailRow label="Owner">{collection.owner}</DetailRow>}
            </DetailBlock>
            {importResult && (
              <DetailBlock title="Last import">
                <DetailRow label="State">
                  <span className="inline-flex items-center gap-2">
                    <ImportStatusMark state={importResult.state} />
                    {importStateText[importResult.state]}
                  </span>
                </DetailRow>
                <DetailRow label="Indexed">{importResult.indexed.toLocaleString()}</DetailRow>
                <DetailRow label="Unchanged">{importResult.unchanged.toLocaleString()}</DetailRow>
                {importResult.incomplete_total > 0 && (
                  <DetailRow label="Incomplete">
                    {importResult.incomplete_total.toLocaleString()}
                  </DetailRow>
                )}
                {importResult.left_out_total > 0 && (
                  <DetailRow label="Left out">
                    {importResult.left_out_total.toLocaleString()}
                  </DetailRow>
                )}
              </DetailBlock>
            )}
          </>
        }
      >
        <div className="flex flex-col gap-4">
          {importResult && (
            <Section
              title={
                isImportBusy(importResult)
                  ? `Importing ${importResult.done} of ${importResult.total}`
                  : importResult.state === "failed"
                    ? "Import stopped"
                    : "Import summary"
              }
            >
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <Badge tone="success">{importResult.indexed} indexed</Badge>
                    {importResult.unchanged > 0 && (
                      <Badge>{importResult.unchanged} unchanged</Badge>
                    )}
                    {importResult.incomplete_total > 0 && (
                      <Badge tone="warning">{importResult.incomplete_total} incomplete</Badge>
                    )}
                    {importResult.left_out_total > 0 && (
                      <Badge tone="danger">{importResult.left_out_total} left out</Badge>
                    )}
                  </div>
                  <Button size="sm" variant="ghost" onClick={() => setImportResult(null)}>
                    Dismiss
                  </Button>
                </div>
                {importResult.error && (
                  <p role="alert" className="text-xs text-danger">
                    {importResult.error}
                  </p>
                )}
                <IncompleteList job={importResult} />
                <LeftOutList job={importResult} />
              </div>
            </Section>
          )}

          <Tabs defaultValue="documents">
            <TabsList variant="line">
              <TabsTrigger value="documents">Documents</TabsTrigger>
              <TabsTrigger value="search">Search</TabsTrigger>
            </TabsList>

            <TabsContent value="documents" className="pt-3">
              {loading && docs.length === 0 ? (
                <p className="text-sm text-muted">Loading documents…</p>
              ) : docs.length === 0 ? (
                <PageEmpty
                  icon={BookOpen}
                  title="No documents indexed yet"
                  action={
                    <Button variant="primary" onClick={() => setAddOpen(true)}>
                      <Plus /> Add document
                    </Button>
                  }
                >
                  Add text or{" "}
                  {standalone ? "upload files" : "import files from a Data volume"}.
                </PageEmpty>
              ) : (
                <DataTable rows={docs} columns={columns} rowKey={(d) => d.id} />
              )}
            </TabsContent>

            <TabsContent value="search" className="pt-3">
              <Section
                title="Test search"
                description="Ask a question to test retrieval against this collection."
              >
                <div className="flex flex-col gap-3">
                  <form onSubmit={handleSearch} className="flex items-center gap-2">
                    <Input
                      value={question}
                      onChange={(e) => setQuestion(e.target.value)}
                      placeholder="Ask a question to test retrieval…"
                      className="flex-1"
                    />
                    <Button type="submit" variant="primary" disabled={searching || !question.trim()}>
                      <Search />
                      <span>{searching ? "Searching…" : "Search"}</span>
                    </Button>
                  </form>
                  {passages && (
                    <div className="flex flex-col gap-2">
                      {passages.length === 0 ? (
                        <p className="text-xs text-muted">No matching passages found.</p>
                      ) : (
                        passages.map((p, idx) => (
                          <article
                            key={`${p.source}-${idx}`}
                            className="rounded-lg border border-border bg-card p-3 text-xs"
                          >
                            <div className="mb-1 flex items-center justify-between text-2xs text-muted">
                              <span className="font-mono">{p.source}</span>
                              <span>score {p.score.toFixed(3)}</span>
                            </div>
                            <p className="whitespace-pre-wrap text-foreground">{p.text}</p>
                          </article>
                        ))
                      )}
                    </div>
                  )}
                </div>
              </Section>
            </TabsContent>
          </Tabs>
        </div>
      </WithRail>

      <Dialog open={addOpen} onOpenChange={setAddOpen}>
        <DialogContent title="Add document">
          <form onSubmit={handleAddDoc} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Source name</label>
              <Input
                value={docSource}
                onChange={(e) => setDocSource(e.target.value)}
                placeholder="e.g. handbook.md"
                required
              />
            </div>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Text</label>
              <Textarea
                value={docText}
                onChange={(e) => setDocText(e.target.value)}
                rows={8}
                placeholder="Paste document text…"
                required
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setAddOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={adding || !docSource.trim() || !docText.trim()}
              >
                {adding ? "Indexing…" : "Index document"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={importOpen} onOpenChange={setImportOpen}>
        <DialogContent title="Import from Data volume">
          <form onSubmit={handleImport} className="space-y-4">
            <p className="text-xs text-muted">
              Reads PDF, Office, OpenDocument, HTML, CSV, JSON, images, and text (up to 2000 files).
              Large imports may take a few minutes.
            </p>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Volume ID</label>
              <Input
                value={volumeId}
                onChange={(e) => setVolumeId(e.target.value)}
                placeholder="Volume securable ID"
                required
              />
            </div>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Folder path</label>
              <Input
                value={volumePath}
                onChange={(e) => setVolumePath(e.target.value)}
                placeholder="/"
              />
            </div>
            {importing && (
              <div className="flex items-center gap-2 rounded-md bg-surface px-3 py-2 text-xs text-muted">
                <Loader2 className="animate-spin text-accent" />
                <span>Starting…</span>
              </div>
            )}
            <DialogFooter>
              <Button
                type="button"
                variant="ghost"
                onClick={() => setImportOpen(false)}
                disabled={importing}
              >
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={importing || !volumeId.trim()}>
                {importing ? "Importing…" : "Import"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Page>
  );
}

export function KnowledgeWorkspace() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const selectedId = searchParams.get("id");

  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [collections, setCollections] = useState<CollectionView[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [creating, setCreating] = useState(false);

  useEffect(() => {
    if (selectedId || !api) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/collections", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setCollections(res.data);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [selectedId, api, workspace]);

  if (selectedId) {
    return <CollectionDetailView collectionId={selectedId} />;
  }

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

  const columns: Column<CollectionView>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (c) => (
        <div className="flex items-center gap-2 font-medium text-foreground">
          <BookOpen className="text-muted" />
          <span>{c.name}</span>
        </div>
      ),
    },
    {
      key: "id",
      header: "ID",
      cell: (c) => <span className="font-mono text-2xs text-muted">{c.id}</span>,
    },
    {
      key: "created",
      header: "Created",
      cell: (c) => <span className="text-xs text-muted">{formatTime(c.created_ms)}</span>,
    },
  ];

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
      {loading && collections.length === 0 ? (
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
          rowKey={(c) => c.id}
          onOpen={(c) => router.push(`/knowledge?id=${encodeURIComponent(c.id)}`)}
        />
      )}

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
    </Page>
  );
}
