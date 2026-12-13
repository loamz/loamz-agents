import { LoadError } from "../LoadError";
import { requireData } from "@/src/lib/useWorkspaceLoad";
import { useState } from "react";
import { KeyRound, Plug, Plus, RefreshCw, Trash2, Wrench } from "lucide-react";
import { Button, DataTable, Page, PageEmpty, Section, confirmAction, toast, type Column } from "@/src/design";
import { formatProblem, formatTime, type Connection, type ConnectionTool } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useConnections } from "@/src/lib/connections";
import { AddConnectionDialog } from "./AddConnectionDialog";
import { ChangeSecretDialog } from "./ChangeSecretDialog";

export function ConnectionsWorkspace() {
  const { workspace, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const { kinds, connections, loading, error, reload } = useConnections();

  const [toolsByConn, setToolsByConn] = useState<Record<string, ConnectionTool[]>>({});
  const [loadingTools, setLoadingTools] = useState<Record<string, boolean>>({});
  const [addOpen, setAddOpen] = useState(false);
  const [changingSecret, setChangingSecret] = useState<Connection | null>(null);

  const kindOf = (connection: Connection) => kinds.find((k) => k.kind === connection.kind);
  const addableKinds = kinds.filter((k) => {
    const mayAdd = isWorkspaceAdmin || !k.only_admins_add;
    const isTaken = k.one_per_workspace && connections.some((c) => c.kind === k.kind);
    return mayAdd && !isTaken;
  });
  const kindOfChanging = changingSecret && kindOf(changingSecret);

  const [toolErrors, setToolErrors] = useState<Record<string, string>>({});
  const loadTools = async (connId: string) => {
    if (!api) return;
    setLoadingTools((p) => ({ ...p, [connId]: true }));
    try {
      const res = await api.GET("/api/v1/workspaces/{ws}/connections/{id}/tools", {
        params: { path: { ws: workspace, id: connId } },
      });
      const tools = requireData(res, "Could not list tools");
      setToolsByConn((previous) => ({ ...previous, [connId]: tools.items }));
      setToolErrors((previous) => ({ ...previous, [connId]: "" }));
    } catch (reason) {
      setToolErrors((previous) => ({ ...previous, [connId]: formatProblem(reason, "Could not list tools") }));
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

  const handleDelete = async (conn: Connection) => {
    if (!api) return;
    const ok = await confirmAction({
      title: `Remove "${conn.name}"?`,
      description: "Its secret is destroyed, and agents that use its tools no longer reach it.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    const res = await api.DELETE("/api/v1/workspaces/{ws}/connections/{id}", {
      params: { path: { ws: workspace, id: conn.id } },
    });
    if (res.error) toast.error(formatProblem(res.error, "Could not remove connection"));
    else toast.success("Connection removed");
    await reload();
  };

  const connColumns: Column<Connection>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (c) => (
        <div className="flex items-center gap-2 font-medium text-foreground">
          <Plug className="text-muted" />
          <span>{c.name}</span>
        </div>
      ),
    },
    {
      key: "kind",
      header: "Kind",
      cell: (c) => <span className="text-xs text-muted">{kindOf(c)?.title ?? c.kind}</span>,
    },
    {
      key: "secret",
      header: "Secret",
      cell: (c) => <span className="text-xs text-muted">{c.has_secret ? "Set" : "—"}</span>,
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
          {c.may_change && (
            <>
              <Button
                size="icon-sm"
                variant="ghost"
                onClick={() => setChangingSecret(c)}
                aria-label={`Change the secret of ${c.name}`}
              >
                <KeyRound className="text-muted" />
              </Button>
              <Button
                size="icon-sm"
                variant="ghost"
                onClick={() => void handleDelete(c)}
                aria-label={`Remove ${c.name}`}
              >
                <Trash2 className="text-danger" />
              </Button>
            </>
          )}
        </div>
      ),
    },
  ];

  const toolColumns: Column<ConnectionTool>[] = [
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

  const addButton = addableKinds.length > 0 && (
    <Button variant="primary" onClick={() => setAddOpen(true)}>
      <Plus />
      <span>Add connection</span>
    </Button>
  );

  return (
    <Page title="Connections" subtitle="What agents of this workspace can call." actions={addButton}>
      {loading && connections.length === 0 ? (
        <p className="text-sm text-muted">Loading connections…</p>
      ) : error ? (
        <LoadError message={error} retry={reload} />
      ) : connections.length === 0 ? (
        <PageEmpty icon={Plug} title="No connections yet" action={addButton}>
          {kinds.length > 0
            ? "Connect a system so that agents of this workspace can use its tools."
            : "This server has no add-ons to connect to."}
        </PageEmpty>
      ) : (
        <div className="flex flex-col gap-6">
          <Section title="Connected systems">
            <DataTable rows={connections} columns={connColumns} rowKey={(c) => c.id} />
          </Section>

          {connections.map((c) => {
            const tools = toolsByConn[c.id];
            const busy = Boolean(loadingTools[c.id]);
            const toolError = toolErrors[c.id];
            if (!busy && !tools && !toolError) return null;
            return (
              <Section key={c.id} title={`Callable tools · ${c.name}`}>
                {busy ? (
                  <p className="text-sm text-muted">Loading tools…</p>
                ) : toolError ? (
                  <LoadError message={toolError} retry={() => loadTools(c.id)} />
                ) : tools && tools.length === 0 ? (
                  <p className="text-sm text-muted">It offers no tools now.</p>
                ) : tools ? (
                  <DataTable rows={tools} columns={toolColumns} rowKey={(t) => t.name} />
                ) : null}
              </Section>
            );
          })}
        </div>
      )}

      <AddConnectionDialog kinds={addableKinds} open={addOpen} onOpenChange={setAddOpen} onAdded={reload} />
      {changingSecret && kindOfChanging && (
        <ChangeSecretDialog
          connection={changingSecret}
          kind={kindOfChanging}
          onClose={() => setChangingSecret(null)}
          onChanged={reload}
        />
      )}
    </Page>
  );
}
