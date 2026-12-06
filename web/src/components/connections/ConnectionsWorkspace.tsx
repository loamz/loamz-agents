"use client";

import { useCallback, useEffect, useState } from "react";
import { Plug, Plus, RefreshCw, Trash2, Wrench } from "lucide-react";
import {
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Page,
  PageEmpty,
  Section,
  confirmAction,
  toast,
  type Column,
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
    if (!api) return;
    let cancelled = false;
    void (async () => {
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/connections", {
          params: { path: { ws: workspace } },
        });
        if (!cancelled && res.data) setConnections(res.data);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace]);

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

  const connColumns: Column<McpConnection>[] = [
    {
      key: "name",
      header: "MCP server",
      width: "fill",
      cell: (c) => (
        <div className="flex items-center gap-2 font-medium text-foreground">
          <Plug className="text-muted" />
          <span>{c.name}</span>
        </div>
      ),
    },
    {
      key: "owner",
      header: "Owner",
      cell: (c) => <span className="text-xs text-muted">{c.owner}</span>,
    },
    {
      key: "created",
      header: "Added",
      cell: (c) => <span className="text-xs text-muted">{formatTime(c.created_ms)}</span>,
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (c) => (
        <div className="inline-flex items-center gap-1">
          <Button
            size="sm"
            variant="secondary"
            disabled={Boolean(loadingTools[c.id])}
            onClick={() => void handleTest(c.id)}
          >
            <RefreshCw />
            <span>{loadingTools[c.id] ? "Loading…" : "Test & list tools"}</span>
          </Button>
          <Button
            size="icon-sm"
            variant="ghost"
            onClick={() => void handleDelete(c)}
            aria-label={`Remove ${c.name}`}
          >
            <Trash2 className="text-danger" />
          </Button>
        </div>
      ),
    },
  ];

  const toolColumns: Column<McpTool>[] = [
    {
      key: "name",
      header: "Tool",
      cell: (t) => (
        <div className="flex items-center gap-2 font-mono text-xs font-medium text-foreground">
          <Wrench className="text-muted" />
          <span>{t.name}</span>
        </div>
      ),
    },
    {
      key: "description",
      header: "Description",
      width: "fill",
      cell: (t) => <span className="text-xs text-muted">{t.description || "—"}</span>,
    },
  ];

  return (
    <Page
      title="Connections"
      subtitle="What agents of this workspace can call."
      actions={
        <Button variant="primary" onClick={() => setAddOpen(true)}>
          <Plus />
          <span>Add MCP server</span>
        </Button>
      }
    >
      {loading && connections.length === 0 ? (
        <p className="text-sm text-muted">Loading connections…</p>
      ) : connections.length === 0 ? (
        <PageEmpty
          icon={Plug}
          title="No MCP connections yet"
          action={
            <Button variant="primary" onClick={() => setAddOpen(true)}>
              <Plus /> Add MCP server
            </Button>
          }
        >
          Connect an MCP server so workspace agents can use its tools.
        </PageEmpty>
      ) : (
        <div className="flex flex-col gap-6">
          <Section title="MCP servers">
            <DataTable rows={connections} columns={connColumns} rowKey={(c) => c.id} />
          </Section>

          {connections.map((c) => {
            const tools = toolsByConn[c.id];
            const busy = Boolean(loadingTools[c.id]);
            if (!busy && !tools) return null;
            return (
              <Section key={c.id} title={`Callable tools · ${c.name}`}>
                {busy ? (
                  <p className="text-sm text-muted">Loading tools…</p>
                ) : tools && tools.length === 0 ? (
                  <p className="text-sm text-muted">Server reported no tools.</p>
                ) : tools ? (
                  <DataTable rows={tools} columns={toolColumns} rowKey={(t) => t.name} />
                ) : null}
              </Section>
            );
          })}
        </div>
      )}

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
                placeholder="https://mcp.example.com/mcp"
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
              <Button
                type="submit"
                variant="primary"
                disabled={adding || !name.trim() || !url.trim()}
              >
                {adding ? "Adding…" : "Add connection"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Page>
  );
}
