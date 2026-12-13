import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useCallback, useState } from "react";
import { ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Input,
  Page,
  Section,
  SettingGroup,
  SettingRow,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
import { formatProblem, formatTime, type EntryView, type EraseReport, type Verified } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { usePeople } from "@/src/lib/people";
import { BudgetPanel } from "./BudgetPanel";

export function SettingsWorkspace() {
  const { workspace, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const { nameOf } = usePeople();

  const [entries, setEntries] = useState<EntryView[]>([]);
  const [nextAfter, setNextAfter] = useState<number | null>(null);
  const [after, setAfter] = useState<number | null>(null);
  const [verified, setVerified] = useState<Verified | null>(null);

  const [eraseSubject, setEraseSubject] = useState("");
  const [erasing, setErasing] = useState(false);
  const [eraseConflict, setEraseConflict] = useState<{ subject: string; message: string } | null>(null);
  const [eraseReport, setEraseReport] = useState<EraseReport | null>(null);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/audit", {
        params: { path: { ws: workspace }, query: after === null ? undefined : { after } },
      });
      if (!isCurrent()) return;
      const page = requireData(result, "Could not load the audit log");
      setEntries((previous) => {
        if (after === null) return page.items;
        const seen = new Set(previous.map((entry) => entry.seq));
        return [...previous, ...page.items.filter((entry) => !seen.has(entry.seq))];
      });
      setNextAfter(page.next ?? null);
    },
    [api, workspace, after],
  );
  const {
    error: loadError,
    reload: load,
    loading: loadingAudit,
  } = useWorkspaceLoad(!!api && isWorkspaceAdmin, read);
  const handleVerifyChain = async () => {
    if (!api) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/audit/verify", {
      params: { path: { ws: workspace } },
    });
    if (res.error || !res.data) {
      toast.error(formatProblem(res.error, "Could not verify audit chain"));
      return;
    }
    setVerified(res.data);
  };

  /** `retry` erases the subject already confirmed, whatever the input says by now. */
  const runErase = async (retry?: string) => {
    const subject = retry ?? eraseSubject.trim();
    if (!api || !subject) return;
    if (!retry) {
      const ok = await confirmAction({
        title: `Erase ${subject}?`,
        description: "This cannot be undone. What they said is erased and workspace records lose their name.",
        confirmLabel: "Erase permanently",
        danger: true,
      });
      if (!ok) return;
    }
    setErasing(true);
    setEraseConflict(null);
    setEraseReport(null);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/erasures", {
        params: { path: { ws: workspace } },
        body: { subject },
      });
      if (res.response.status === 409) {
        setEraseConflict({
          subject,
          message: `A conversation of ${subject} is still being answered (it has been told to stop). Try again in a moment.`,
        });
        return;
      }
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not erase subject"));
        return;
      }
      setEraseReport(res.data);
      setEraseSubject("");
      toast.success("Subject erased from workspace");
    } finally {
      setErasing(false);
    }
  };

  if (!isWorkspaceAdmin) {
    return (
      <Page title="Settings" subtitle="Workspace administration and limits.">
        <Section title="Access restricted">
          <p className="text-sm text-muted">
            Workspace budget, audit and erasure settings are available to workspace admins only.
          </p>
        </Section>
      </Page>
    );
  }

  const auditColumns: Column<EntryView>[] = [
    {
      key: "seq",
      header: "#",
      cell: (e) => <span className="font-mono text-2xs text-muted">{e.seq}</span>,
    },
    {
      key: "action",
      header: "Action",
      cell: (e) => <span className="font-mono text-xs text-foreground">{e.action}</span>,
    },
    {
      key: "actor",
      header: "Actor",
      cell: (e) => <span className="text-xs text-muted">{nameOf(e.actor) ?? e.actor}</span>,
    },
    {
      key: "target",
      header: "Target",
      width: "fill",
      cell: (e) => <span className="font-mono text-2xs text-muted">{nameOf(e.target) ?? e.target}</span>,
    },
    {
      key: "at",
      header: "Time",
      cell: (e) => <span className="text-xs text-muted">{formatTime(e.at_ms)}</span>,
    },
  ];

  return (
    <Page title="Settings" subtitle="Workspace token budgets, audit trail and erasure.">
      <Tabs defaultValue="budget" className="space-y-6">
        <TabsList variant="line">
          <TabsTrigger value="budget">Budget</TabsTrigger>
          <TabsTrigger value="audit">Audit</TabsTrigger>
          <TabsTrigger value="erase">Erase</TabsTrigger>
        </TabsList>

        <TabsContent value="budget">
          <BudgetPanel />
        </TabsContent>

        <TabsContent value="audit" className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              {verified && (
                <Badge tone={verified.intact ? "success" : "danger"} className="gap-1.5">
                  {verified.intact ? <ShieldCheck /> : <ShieldAlert />}
                  <span>
                    {verified.intact ? "Audit chain intact" : `Broken at seq ${verified.broken_at ?? "?"}`}
                  </span>
                </Badge>
              )}
            </div>
            <Button size="md" variant="secondary" onClick={() => void handleVerifyChain()}>
              <ShieldCheck />
              <span>Verify chain</span>
            </Button>
          </div>
          {loadError ? (
            <LoadError message={loadError} retry={load} />
          ) : loadingAudit && !entries.length ? (
            <p>Loading audit entries…</p>
          ) : (
            <DataTable
              rows={entries}
              columns={auditColumns}
              rowKey={(e) => String(e.seq)}
              empty="No audit entries yet."
            />
          )}
          {!loadError && nextAfter !== null && (
            <div className="flex justify-center">
              <Button size="md" variant="secondary" disabled={loadingAudit} onClick={() => setAfter(nextAfter)}>
                {loadingAudit ? "Loading…" : "Load more"}
              </Button>
            </div>
          )}
        </TabsContent>

        <TabsContent value="erase" className="space-y-4">
          <SettingGroup
            title="Erase person from workspace"
            description="Removes what they said and strips their name from workspace records. Cannot be undone."
          >
            <SettingRow
              label="Subject ID"
              description="Enter the subject claim (e.g. sub) to permanently erase."
            >
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void runErase();
                }}
                className="flex flex-wrap items-center gap-2"
              >
                <Input
                  value={eraseSubject}
                  onChange={(e) => setEraseSubject(e.target.value)}
                  placeholder="Subject ID (e.g. sub claim)"
                  className="w-64 font-mono"
                  required
                />
                <Button type="submit" size="md" variant="danger" disabled={erasing || !eraseSubject.trim()}>
                  <Trash2 />
                  <span>{erasing ? "Erasing…" : "Erase"}</span>
                </Button>
              </form>
            </SettingRow>
          </SettingGroup>

          {eraseConflict && (
            <div className="flex items-center justify-between gap-3 rounded-xl border border-warning/40 bg-warning/10 px-4 py-3 text-xs">
              <span className="text-foreground">{eraseConflict.message}</span>
              <Button
                size="md"
                variant="secondary"
                disabled={erasing}
                onClick={() => void runErase(eraseConflict.subject)}
              >
                Try again
              </Button>
            </div>
          )}

          {eraseReport && (
            <div className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
              Erased: {eraseReport.conversations} conversation(s), {eraseReport.agents_deleted} agent(s),{" "}
              {eraseReport.workflows_deleted} workflow(s), {eraseReport.workflow_runs} workflow run(s).
            </div>
          )}
        </TabsContent>
      </Tabs>
    </Page>
  );
}
