"use client";

import { useCallback, useEffect, useState } from "react";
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
import {
  formatProblem,
  formatTime,
  type EntryView,
  type EraseReport,
  type IdentityView,
  type Verified,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { BudgetPanel } from "./BudgetPanel";

export function SettingsWorkspace() {
  const { workspace, serverMe, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const [entries, setEntries] = useState<EntryView[]>([]);
  const [nextAfter, setNextAfter] = useState<number | null>(null);
  const [loadingAudit, setLoadingAudit] = useState(false);
  const [verified, setVerified] = useState<Verified | null>(null);

  const [identity, setIdentity] = useState<IdentityView | null>(null);
  const [identityToken, setIdentityToken] = useState("");
  const [savingIdentity, setSavingIdentity] = useState(false);

  const [eraseSubject, setEraseSubject] = useState("");
  const [erasing, setErasing] = useState(false);
  const [eraseConflict, setEraseConflict] = useState<{ subject: string; message: string } | null>(null);
  const [eraseReport, setEraseReport] = useState<EraseReport | null>(null);

  const loadAudit = useCallback(
    async (after?: number | null) => {
      if (!api) return;
      setLoadingAudit(true);
      try {
        const res = await api.GET("/api/v1/workspaces/{ws}/audit", {
          params: {
            path: { ws: workspace },
            query: after !== null && after !== undefined ? { after } : undefined,
          },
        });
        if (res.data) {
          setEntries((prev) => (after ? [...prev, ...res.data!.items] : res.data!.items));
          setNextAfter(res.data.next ?? null);
        }
      } finally {
        setLoadingAudit(false);
      }
    },
    [api, workspace],
  );

  useEffect(() => {
    if (!isWorkspaceAdmin || !api) return;
    let cancelled = false;
    void (async () => {
      const [auditRes, idRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/audit", {
          params: { path: { ws: workspace } },
        }),
        standalone
          ? Promise.resolve(null)
          : api.GET("/api/v1/workspaces/{ws}/workflow-identity", {
              params: { path: { ws: workspace } },
            }),
      ]);
      if (cancelled) return;
      if (auditRes.data) {
        setEntries(auditRes.data.items);
        setNextAfter(auditRes.data.next ?? null);
      }
      setLoadingAudit(false);
      if (idRes?.data) setIdentity(idRes.data);
    })();
    return () => {
      cancelled = true;
    };
  }, [isWorkspaceAdmin, api, workspace, standalone]);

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

  const handleSetIdentity = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !identityToken.trim()) return;
    setSavingIdentity(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/workflow-identity", {
        params: { path: { ws: workspace } },
        body: { token: identityToken.trim() },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not save workflow identity"));
        return;
      }
      setIdentity(res.data);
      setIdentityToken("");
      toast.success("Workflow identity token saved");
    } finally {
      setSavingIdentity(false);
    }
  };

  const handleClearIdentity = async () => {
    if (!api) return;
    setSavingIdentity(true);
    try {
      const res = await api.DELETE("/api/v1/workspaces/{ws}/workflow-identity", {
        params: { path: { ws: workspace } },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Could not clear workflow identity"));
        return;
      }
      setIdentity({ configured: false });
      toast.success("Workflow identity cleared");
    } finally {
      setSavingIdentity(false);
    }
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
            Workspace budget, audit, workflow identity, and erasure settings are available to
            workspace admins only.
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
      cell: (e) => <span className="text-xs text-muted">{e.actor}</span>,
    },
    {
      key: "target",
      header: "Target",
      width: "fill",
      cell: (e) => <span className="font-mono text-2xs text-muted">{e.target}</span>,
    },
    {
      key: "at",
      header: "Time",
      cell: (e) => <span className="text-xs text-muted">{formatTime(e.at_ms)}</span>,
    },
  ];

  return (
    <Page title="Settings" subtitle="Workspace token budgets, audit trail, workflow identity, and erasure.">
      <Tabs defaultValue="budget" className="space-y-6">
        <TabsList variant="line">
          <TabsTrigger value="budget">Budget</TabsTrigger>
          <TabsTrigger value="audit">Audit</TabsTrigger>
          {!standalone && <TabsTrigger value="identity">Workflow identity</TabsTrigger>}
          <TabsTrigger value="erase">Erase</TabsTrigger>
        </TabsList>

        <TabsContent value="budget" className="max-w-3xl">
          <BudgetPanel />
        </TabsContent>

        <TabsContent value="audit" className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              {verified && (
                <Badge tone={verified.intact ? "success" : "danger"} className="gap-1.5">
                  {verified.intact ? <ShieldCheck /> : <ShieldAlert />}
                  <span>
                    {verified.intact
                      ? "Audit chain intact"
                      : `Broken at seq ${verified.broken_at ?? "?"}`}
                  </span>
                </Badge>
              )}
            </div>
            <Button size="md" variant="secondary" onClick={() => void handleVerifyChain()}>
              <ShieldCheck />
              <span>Verify chain</span>
            </Button>
          </div>
          <DataTable
            rows={entries}
            columns={auditColumns}
            rowKey={(e) => String(e.seq)}
            empty="No audit entries yet."
          />
          {nextAfter !== null && (
            <div className="flex justify-center">
              <Button
                size="md"
                variant="secondary"
                disabled={loadingAudit}
                onClick={() => void loadAudit(nextAfter)}
              >
                {loadingAudit ? "Loading…" : "Load more"}
              </Button>
            </div>
          )}
        </TabsContent>

        {!standalone && (
          <TabsContent value="identity" className="max-w-3xl space-y-6">
            <SettingGroup
              title="Workflow Data identity"
              description="Service principal token used when an approved workflow reads Data catalogs. Write-only."
            >
              <SettingRow label="Status" description="Current configuration state for this workspace.">
                <Badge tone={identity?.configured ? "success" : "neutral"}>
                  {identity?.configured ? "Configured" : "Not set"}
                </Badge>
              </SettingRow>
              <SettingRow
                label="Service principal token"
                description="Paste a token to configure or rotate the workflow Data identity."
              >
                <form onSubmit={handleSetIdentity} className="flex flex-wrap items-center gap-2">
                  <Input
                    type="password"
                    value={identityToken}
                    onChange={(e) => setIdentityToken(e.target.value)}
                    placeholder="Paste service principal token…"
                    className="w-64"
                  />
                  <Button type="submit" size="md" disabled={savingIdentity || !identityToken.trim()}>
                    Save token
                  </Button>
                  {identity?.configured && (
                    <Button
                      type="button"
                      size="md"
                      variant="secondary"
                      disabled={savingIdentity}
                      onClick={() => void handleClearIdentity()}
                    >
                      Clear token
                    </Button>
                  )}
                </form>
              </SettingRow>
            </SettingGroup>
          </TabsContent>
        )}

        <TabsContent value="erase" className="max-w-3xl space-y-4">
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
              <Button size="md" variant="secondary" disabled={erasing} onClick={() => void runErase(eraseConflict.subject)}>
                Try again
              </Button>
            </div>
          )}

          {eraseReport && (
            <div className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
              Erased: {eraseReport.conversations} conversation(s),{" "}
              {eraseReport.agents_deleted} agent(s), {eraseReport.workflows_deleted}{" "}
              workflow(s), {eraseReport.workflow_runs} workflow run(s).
            </div>
          )}
        </TabsContent>
      </Tabs>
    </Page>
  );
}
