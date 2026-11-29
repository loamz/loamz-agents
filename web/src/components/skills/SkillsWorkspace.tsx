"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { ArrowLeft, GraduationCap, Plus, Trash2 } from "lucide-react";
import { Badge, Button, DataTable, Textarea, confirmAction, toast, type Column } from "@/src/design";
import { formatProblem, type SkillDetail, type SkillSummary } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

const TEMPLATE = `---
name: my-skill
description: When an agent should use this, in one sentence.
---

# How to do it

Write the steps, the judgement calls and the mistakes to avoid.
`;

const NEW = "+new";

function SkillEditor({ name }: { name: string }) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const creating = name === NEW;
  const [skill, setSkill] = useState<SkillDetail | null>(null);
  const [markdown, setMarkdown] = useState(creating ? TEMPLATE : "");
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);

  const load = useCallback(async () => {
    if (!api || creating) return;
    const res = await api.GET("/api/v1/workspaces/{ws}/skills/{name}", { params: { path: { ws: workspace, name } } });
    if (!res.data) {
      setMissing(true);
      return;
    }
    setSkill(res.data);
    setMarkdown(res.data.markdown);
  }, [api, workspace, name, creating]);

  useEffect(() => {
    void load();
  }, [load]);

  const act = async (work: () => Promise<{ error?: unknown }>, done: string, after: () => void | Promise<void>) => {
    setBusy(true);
    try {
      const res = await work();
      if (res.error) {
        toast.error(formatProblem(res.error, "That did not work"));
        return;
      }
      toast.success(done);
      await after();
    } finally {
      setBusy(false);
    }
  };

  if (!api) return null;
  if (missing) return <p className="m-auto text-sm text-muted">Skill not found.</p>;
  if (!creating && !skill) return <p className="m-auto text-sm text-muted">Loading skill…</p>;

  const path = { ws: workspace, name };
  const editable = creating || Boolean(skill?.mine && !skill.builtin);

  const save = async () => {
    if (!creating) {
      await act(() => api.POST("/api/v1/workspaces/{ws}/skills/{name}/versions", { params: { path }, body: { markdown } }), "Saved a new version", load);
      return;
    }
    setBusy(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/skills", { params: { path: { ws: workspace } }, body: { markdown } });
      if (!res.data) {
        toast.error(formatProblem(res.error, "Could not create the skill"));
        return;
      }
      toast.success(`Created ${res.data.name}`);
      router.replace(`/skills?name=${encodeURIComponent(res.data.name)}`);
    } finally {
      setBusy(false);
    }
  };

  const publish = (version: number) =>
    act(
      () => api.PUT("/api/v1/workspaces/{ws}/skills/{name}/published", { params: { path }, body: { version } }),
      version === 0 ? "Taken back" : `Published v${version}`,
      load,
    );

  const remove = async () => {
    const ok = await confirmAction({
      title: `Delete ${name}?`,
      description: "Agents that have it attached lose it at their next answer.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    await act(() => api.DELETE("/api/v1/workspaces/{ws}/skills/{name}", { params: { path } }), "Skill deleted", () => router.replace("/skills"));
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <div className="flex min-w-0 items-center gap-2.5">
          <Link href="/skills" aria-label="Back to Skills" className="flex size-8 items-center justify-center rounded-md text-muted hover:bg-card-hover hover:text-foreground">
            <ArrowLeft />
          </Link>
          <h1 className="truncate text-sm font-semibold text-foreground">{creating ? "New skill" : name}</h1>
          {skill?.builtin && <Badge>Built in</Badge>}
          {skill && !skill.builtin && (
            <Badge tone={skill.published_version > 0 ? "success" : "neutral"}>
              {skill.published_version > 0 ? `Published v${skill.published_version}` : "Draft"}
            </Badge>
          )}
        </div>
        {editable && skill && (
          <div className="flex items-center gap-2">
            {skill.published_version > 0 && (
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => void publish(0)}>
                Unpublish
              </Button>
            )}
            {skill.version > skill.published_version && (
              <Button size="sm" disabled={busy} onClick={() => void publish(skill.version)}>
                Publish v{skill.version}
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={() => void remove()} aria-label="Delete skill">
              <Trash2 className="text-danger" />
            </Button>
          </div>
        )}
      </header>
      <div className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-2xl space-y-3">
          <Textarea
            value={markdown}
            onChange={(e) => setMarkdown(e.target.value)}
            readOnly={!editable}
            rows={22}
            aria-label="SKILL.md"
            className="font-mono text-xs"
          />
          {editable && (
            <div className="flex justify-end">
              <Button size="sm" disabled={busy || !markdown.trim() || markdown === skill?.markdown} onClick={() => void save()}>
                {creating ? "Create skill" : "Save new version"}
              </Button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export function SkillsWorkspace() {
  const router = useRouter();
  const selected = useSearchParams().get("name");
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [skills, setSkills] = useState<SkillSummary[] | null>(null);

  useEffect(() => {
    if (!api || selected) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/skills", { params: { path: { ws: workspace } } });
      if (!cancelled) setSkills(res.data?.items ?? []);
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, selected]);

  // Remounted per skill, so one skill's text can never be saved onto another.
  if (selected) return <SkillEditor key={selected} name={selected} />;

  const columns: Column<SkillSummary>[] = [
    {
      key: "name",
      header: "Skill",
      width: "fill",
      cell: (s) => (
        <div className="flex min-w-0 items-center gap-2">
          <GraduationCap className="shrink-0 text-muted" />
          <div className="min-w-0">
            <div className="font-medium text-foreground">{s.name}</div>
            <div className="truncate text-2xs text-muted">{s.description}</div>
          </div>
        </div>
      ),
    },
    {
      key: "status",
      header: "Status",
      cell: (s) =>
        s.builtin ? <Badge>Built in</Badge> : <Badge tone={s.published_version > 0 ? "success" : "neutral"}>{s.published_version > 0 ? `v${s.published_version}` : "Draft"}</Badge>,
    },
  ];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-border px-4">
        <h1 className="text-sm font-semibold text-foreground">Skills</h1>
        <Button size="sm" onClick={() => router.push(`/skills?name=${encodeURIComponent(NEW)}`)}>
          <Plus />
          <span>New skill</span>
        </Button>
      </header>
      <div className="flex-1 overflow-y-auto p-6">
        {skills === null ? (
          <p className="text-sm text-muted">Loading skills…</p>
        ) : (
          <DataTable rows={skills} columns={columns} rowKey={(s) => s.name} onOpen={(s) => router.push(`/skills?name=${encodeURIComponent(s.name)}`)} />
        )}
      </div>
    </div>
  );
}
