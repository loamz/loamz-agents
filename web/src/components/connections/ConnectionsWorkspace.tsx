"use client";

import { useCallback, useEffect, useState } from "react";
import { Plug, Plus, RefreshCw, Trash2, Wrench } from "lucide-react";
import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  confirmAction,
  toast,
} from "@/src/design";
import { formatProblem, formatTime, type McpConnection, type McpTool } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function ConnectionsWorkspace() {
  const { workspace } = useAuth();
  const api = useAgentsApi();

  const [connections, setConnections] = useState<McpConnection[]>([]);
  const [loading, setLoading] = useState(true);
  const [toolsByConn, setToolsByConn] = useState<Record<string, McpTool[]>>({});
  const [loadingTools, setLoadingTools] = useState<Record<string, boolean>>({});

  const [addOpen, setAddOpen] = useState(false);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [credential, setCredential] = useState("");
  const [adding, setAdding] = useState(false);

  const load = useCallback(async () => {
    if (!api) return;
    setLoading(true);
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/connections", {
        params: { path: { ws: workspace } },
      });
      if (res.data) setConnections(res.data);
    } finally {
      setLoading(false);
    }
  }, [api, workspace]);

  useEffect(() => {
    void load();
  }, [load]);

  const loadTools = async (connId: string) => {
    if (!api) return;
    setLoadingTools((p) => ({ ...p, [connId]: true }));
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/connections/{id}/tools", {
        params: { path: { ws: workspace, id: connId } },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not list tools"));
        return;
      }
      if (res.data) {
        setToolsByConn((p) => ({ ...p, [connId]: res.data! }));
      }
    } finally {
      setLoadingTools((p) => ({ ...p, [connId]: false }));
    }
  };

  const handleTest = async (connId: string) => {
    if (!api) return;
    const res = await api.POST("/api/v1/workspaces/{ws}/connections/{id}/test", {
      params: { path: { ws: workspace, id: connId } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Connection check failed"));
      return;
    }
    toast.success("Connection reachable");
    await loadTools(connId);
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !name.trim() || !url.trim()) return;
    setAdding(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/connections", {
        params: { path: { ws: workspace } },
        body: {
          name: name.trim(),
          url: url.trim(),
          credential: credential.trim() || null,
        },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not add connection"));
        return;
      }
      toast.success("MCP connection added");
      setName("");
      setUrl("");
      setCredential("");
      setAddOpen(false);
      await load();
    } finally {
      setAdding(false);
    }
  };

  const handleDelete = async (conn: McpConnection) => {
    if (!api) return;
    const ok = await confirmAction({
      title: `Remove "${conn.name}"?`,
      description: "Agents using its mcp.<connection>.<tool> tools will no longer reach this server.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/connections/{id}", {
      params: { path: { ws: workspace, id: conn.id } },
    });
    if (res.error) {
      toast.error(formatProblem(res.error, "Could not remove connection"));
      return;
    }
    toast.success("Connection removed");
    await load();
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <h1 className="text-sm font-semibold text-foreground">Connections</h1>
        <Button size="sm" onClick={() => setAddOpen(true)}>
          <Plus />
          <span>Add MCP server</span>
        </Button>
      </header>

      <div className="flex-1 space-y-4 overflow-y-auto p-6">
        {loading && connections.length === 0 ? (
          <p className="text-sm text-muted">Loading connections…</p>
        ) : connections.length === 0 ? (
          <div className="rounded-xl border border-border bg-card p-8 text-center">
            <p className="text-sm font-medium text-foreground">No MCP connections</p>
            <p className="mt-1 text-xs text-muted">
              Connect an MCP server so workspace agents can use its tools.
            </p>
            <Button size="sm" className="mt-4" onClick={() => setAddOpen(true)}>
              Add MCP server
            </Button>
          </div>
        ) : (
          <div className="space-y-3">
            {connections.map((c) => {
              const tools = toolsByConn[c.id];
              const busy = Boolean(loadingTools[c.id]);
              return (
                <div key={c.id} className="rounded-xl border border-border bg-card p-4">
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex min-w-0 items-center gap-2.5">
                      <Plug className="shrink-0 text-muted" />
                      <div className="min-w-0">
                        <div className="truncate text-sm font-semibold text-foreground">{c.name}</div>
                        <div className="text-2xs text-muted">Added {formatTime(c.created_ms)}</div>
                      </div>
                    </div>
                    <div className="flex items-center gap-2">
                      <Button size="sm" variant="secondary" onClick={() => void handleTest(c.id)}>
                        <RefreshCw />
                        <span>Test & list tools</span>
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => void handleDelete(c)}
                        aria-label={`Remove ${c.name}`}
                      >
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                  </div>
                  {busy && <p className="mt-3 text-xs text-muted">Loading tools…</p>}
                  {tools && (
                    <div className="mt-3 border-t border-border pt-3">
                      {tools.length === 0 ? (
                        <p className="text-xs text-muted">Server reported no tools.</p>
                      ) : (
                        <div className="flex flex-wrap gap-2">
                          {tools.map((t) => (
                            <Badge key={t.name} className="gap-1.5 font-mono">
                              <Wrench className="size-3" />
                              <span>{t.name}</span>
                            </Badge>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      <Dialog open={addOpen} onOpenChange={setAddOpen}>
        <DialogContent title="Add MCP server">
          <form onSubmit={handleAdd} className="space-y-4">
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">Name</label>
              <Input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. github"
                required
              />
            </div>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">URL</label>
              <Input
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="https://mcp.example.com/sse"
                required
              />
            </div>
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-foreground">
                Credential (optional)
              </label>
              <Input
                type="password"
                value={credential}
                onChange={(e) => setCredential(e.target.value)}
                placeholder="Bearer token or secret (write-only)"
              />
              <p className="text-2xs text-muted">
                Stored encrypted on the server and never shown again.
              </p>
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setAddOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={adding || !name.trim() || !url.trim()}>
                {adding ? "Adding…" : "Add connection"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}
