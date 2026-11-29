"use client";

import { useCallback, useEffect, useState } from "react";
import { Gauge, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  Input,
  Meter,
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
  type BudgetView,
  type EntryView,
  type EraseReport,
  type IdentityView,
  type Verified,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function SettingsWorkspace() {
  const { workspace, serverMe, isWorkspaceAdmin } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const [budget, setBudget] = useState<BudgetView | null>(null);
  const [limitInput, setLimitInput] = useState("");
  const [savingBudget, setSavingBudget] = useState(false);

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

  const loadBudget = useCallback(async () => {
    if (!api) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/budget", {
      params: { path: { ws: workspace } },
    });
    if (res.data) {
      setBudget(res.data);
      setLimitInput(
        res.data.limit_tokens !== null && res.data.limit_tokens !== undefined
          ? String(res.data.limit_tokens)
          : "",
      );
    } else {
      setBudget(null);
    }
  }, [api, workspace]);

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

  const loadIdentity = useCallback(async () => {
    if (!api || standalone) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/workflow-identity", {
      params: { path: { ws: workspace } },
    });
    if (res.data) setIdentity(res.data);
  }, [api, workspace, standalone]);

  useEffect(() => {
    if (!isWorkspaceAdmin) return;
    void loadBudget();
    void loadAudit(null);
    void loadIdentity();
  }, [isWorkspaceAdmin, loadBudget, loadAudit, loadIdentity]);

  const handleSaveBudget = async (limitTokens: number | null) => {
    if (!api) return;
    setSavingBudget(true);
    try {
      const res = await api.PUT("/api/v1/workspaces/{ws}/budget", {
        params: { path: { ws: workspace } },
        body: { limit_tokens: limitTokens },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not update budget"));
        return;
      }
      setBudget(res.data);
      setLimitInput(
        res.data.limit_tokens !== null && res.data.limit_tokens !== undefined
          ? String(res.data.limit_tokens)
          : "",
      );
      toast.success(limitTokens === null ? "Budget limit cleared" : "Budget limit updated");
    } finally {
      setSavingBudget(false);
    }
  };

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
      <div className="flex h-full flex-col overflow-hidden">
        <header className="flex h-12 shrink-0 items-center border-b border-border px-4">
          <h1 className="text-sm font-semibold text-foreground">Settings</h1>
        </header>
        <div className="p-6">
          <div className="rounded-xl border border-border bg-card p-6 text-sm text-muted">
            Workspace budget, audit, workflow identity, and erasure settings are available to
            workspace admins only.
          </div>
        </div>
      </div>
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

  const pct =
    budget && budget.limit_tokens && budget.limit_tokens > 0
      ? Math.min(100, Math.round((budget.used_tokens / budget.limit_tokens) * 100))
      : 0;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center border-b border-border px-4">
        <h1 className="text-sm font-semibold text-foreground">Settings</h1>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        <Tabs defaultValue="budget" className="space-y-6">
          <TabsList>
            <TabsTrigger value="budget">Budget</TabsTrigger>
            <TabsTrigger value="audit">Audit</TabsTrigger>
            {!standalone && <TabsTrigger value="identity">Workflow identity</TabsTrigger>}
            <TabsTrigger value="erase">Erase</TabsTrigger>
          </TabsList>

          <TabsContent value="budget" className="max-w-xl space-y-4">
            {budget ? (
              <div className="rounded-xl border border-border bg-card p-5 space-y-4">
                <div className="flex items-center justify-between">
                  <div>
                    <h2 className="text-sm font-semibold text-foreground">
                      {budget.window_days}-day token budget
                    </h2>
                    <p className="text-xs text-muted">
                      Used {budget.used_tokens.toLocaleString()} tokens
                      {budget.limit_tokens !== null && budget.limit_tokens !== undefined
                        ? ` of ${budget.limit_tokens.toLocaleString()} (${pct}%)`
                        : " (no limit set)"}
                    </p>
                  </div>
                </div>
                {budget.limit_tokens !== null && budget.limit_tokens !== undefined && (
                  <Meter
                    icon={Gauge}
                    label="Tokens used"
                    used={budget.used_tokens}
                    limit={budget.limit_tokens}
                  />
                )}
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    const parsed = Number(limitInput.trim());
                    if (!Number.isFinite(parsed) || parsed < 0) {
                      toast.error("Enter a valid non-negative token limit");
                      return;
                    }
                    void handleSaveBudget(Math.floor(parsed));
                  }}
                  className="flex items-center gap-2 pt-2"
                >
                  <Input
                    type="number"
                    min={0}
                    value={limitInput}
                    onChange={(e) => setLimitInput(e.target.value)}
                    placeholder="Token limit"
                    className="max-w-xs"
                  />
                  <Button type="submit" size="sm" disabled={savingBudget || !limitInput.trim()}>
                    Set limit
                  </Button>
                  {budget.limit_tokens !== null && budget.limit_tokens !== undefined && (
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      disabled={savingBudget}
                      onClick={() => void handleSaveBudget(null)}
                    >
                      Clear limit
                    </Button>
                  )}
                </form>
              </div>
            ) : (
              <p className="text-xs text-muted">Loading budget…</p>
            )}
          </TabsContent>

          <TabsContent value="audit" className="space-y-4">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                {verified && (
                  <Badge tone={verified.intact ? "success" : "danger"} className="gap-1.5">
                    {verified.intact ? <ShieldCheck className="size-3.5" /> : <ShieldAlert className="size-3.5" />}
                    <span>
                      {verified.intact
                        ? "Audit chain intact"
                        : `Broken at seq ${verified.broken_at ?? "?"}`}
                    </span>
                  </Badge>
                )}
              </div>
              <Button size="sm" variant="secondary" onClick={() => void handleVerifyChain()}>
                <ShieldCheck />
                <span>Verify chain</span>
              </Button>
            </div>
            <DataTable rows={entries} columns={auditColumns} rowKey={(e) => String(e.seq)} />
            {nextAfter !== null && (
              <div className="flex justify-center">
                <Button
                  size="sm"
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
            <TabsContent value="identity" className="max-w-xl space-y-4">
              <div className="rounded-xl border border-border bg-card p-5 space-y-4">
                <div className="flex items-center justify-between">
                  <div>
                    <h2 className="text-sm font-semibold text-foreground">
                      Workflow Data identity
                    </h2>
                    <p className="text-xs text-muted">
                      Service principal token used when an approved workflow reads Data catalogs.
                      Write-only.
                    </p>
                  </div>
                  <Badge tone={identity?.configured ? "success" : "neutral"}>
                    {identity?.configured ? "Configured" : "Not set"}
                  </Badge>
                </div>
                <form onSubmit={handleSetIdentity} className="space-y-3">
                  <Input
                    type="password"
                    value={identityToken}
                    onChange={(e) => setIdentityToken(e.target.value)}
                    placeholder="Paste service principal token…"
                  />
                  <div className="flex items-center gap-2">
                    <Button type="submit" size="sm" disabled={savingIdentity || !identityToken.trim()}>
                      Save token
                    </Button>
                    {identity?.configured && (
                      <Button
                        type="button"
                        size="sm"
                        variant="secondary"
                        disabled={savingIdentity}
                        onClick={() => void handleClearIdentity()}
                      >
                        Clear token
                      </Button>
                    )}
                  </div>
                </form>
              </div>
            </TabsContent>
          )}

          <TabsContent value="erase" className="max-w-xl space-y-4">
            <div className="rounded-xl border border-border bg-card p-5 space-y-4">
              <div>
                <h2 className="text-sm font-semibold text-foreground">Erase person from workspace</h2>
                <p className="mt-1 text-xs text-muted">
                  Removes what they said and strips their name from workspace records. Cannot be
                  undone.
                </p>
              </div>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void runErase();
                }}
                className="flex items-center gap-2"
              >
                <Input
                  value={eraseSubject}
                  onChange={(e) => setEraseSubject(e.target.value)}
                  placeholder="Subject ID (e.g. sub claim)"
                  className="flex-1 font-mono"
                  required
                />
                <Button type="submit" size="sm" variant="danger" disabled={erasing || !eraseSubject.trim()}>
                  <Trash2 />
                  <span>{erasing ? "Erasing…" : "Erase"}</span>
                </Button>
              </form>
              {eraseConflict && (
                <div className="flex items-center justify-between gap-3 rounded-lg border border-warning/40 bg-warning/10 p-3 text-xs">
                  <span className="text-foreground">{eraseConflict.message}</span>
                  <Button size="sm" variant="secondary" disabled={erasing} onClick={() => void runErase(eraseConflict.subject)}>
                    Try again
                  </Button>
                </div>
              )}
              {eraseReport && (
                <div className="rounded-lg border border-border bg-surface p-3 text-xs text-muted">
                  Erased: {eraseReport.conversations} conversation(s),{" "}
                  {eraseReport.agents_deleted} agent(s), {eraseReport.workflows_deleted}{" "}
                  workflow(s), {eraseReport.workflow_runs} workflow run(s).
                </div>
              )}
            </div>
          </TabsContent>
        </Tabs>
      </div>
    </div>
  );
}
