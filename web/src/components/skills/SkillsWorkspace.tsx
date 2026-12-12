"use client";

import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useEffect, useState } from "react";
import { GraduationCap, Plus, Trash2 } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DataTable,
  DetailBlock,
  DetailRow,
  ObjectHeader,
  Page,
  PageEmpty,
  Section,
  Textarea,
  WithRail,
  confirmAction,
  toast,
  type Column,
} from "@/src/design";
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
    const res = await api.GET("/api/v1/workspaces/{ws}/skills/{name}", {
      params: { path: { ws: workspace, name } },
    });
    if (!res.data) {
      setMissing(true);
      return;
    }
    setSkill(res.data);
    setMarkdown(res.data.markdown);
  }, [api, workspace, name, creating]);

  useEffect(() => {
    if (!api || creating) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/skills/{name}", {
        params: { path: { ws: workspace, name } },
      });
      if (cancelled) return;
      if (!res.data) {
        setMissing(true);
        return;
      }
      setSkill(res.data);
      setMarkdown(res.data.markdown);
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, name, creating]);

  const act = async (
    work: () => Promise<{ error?: unknown }>,
    done: string,
    after: () => void | Promise<void>,
  ) => {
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
  if (missing) {
    return (
      <Page title="Skill not found" onBack={() => router.push("/skills")}>
        <PageEmpty icon={GraduationCap} title="Skill not found">
          You cannot see this skill, or it was deleted.
        </PageEmpty>
      </Page>
    );
  }
  if (!creating && !skill) {
    return (
      <Page title={name} onBack={() => router.push("/skills")}>
        <p className="text-sm text-muted">Loading skill…</p>
      </Page>
    );
  }

  const path = { ws: workspace, name };
  const editable = creating || Boolean(skill?.mine && !skill.builtin);

  const save = async () => {
    if (!creating) {
      await act(
        () =>
          api.POST("/api/v1/workspaces/{ws}/skills/{name}/versions", {
            params: { path },
            body: { markdown },
          }),
        "Saved a new version",
        load,
      );
      return;
    }
    setBusy(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/skills", {
        params: { path: { ws: workspace } },
        body: { markdown },
      });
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
      () =>
        api.PUT("/api/v1/workspaces/{ws}/skills/{name}/published", {
          params: { path },
          body: { version },
        }),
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
    await act(
      () => api.DELETE("/api/v1/workspaces/{ws}/skills/{name}", { params: { path } }),
      "Skill deleted",
      () => router.replace("/skills"),
    );
  };

  return (
    <Body>
      <ObjectHeader
        crumbs={[
          { label: "Skills", onClick: () => router.push("/skills") },
          { label: creating ? "New skill" : name },
        ]}
        icon={GraduationCap}
        title={creating ? "New skill" : name}
        tools={
          <>
            {skill?.builtin && <Badge>Built in</Badge>}
            {skill && !skill.builtin && (
              <Badge tone={skill.published_version > 0 ? "success" : "neutral"}>
                {skill.published_version > 0 ? `Published v${skill.published_version}` : "Draft"}
              </Badge>
            )}
          </>
        }
        actions={
          editable && skill ? (
            <>
              {skill.published_version > 0 && (
                <Button variant="secondary" disabled={busy} onClick={() => void publish(0)}>
                  Unpublish
                </Button>
              )}
              {skill.version > skill.published_version && (
                <Button variant="primary" disabled={busy} onClick={() => void publish(skill.version)}>
                  Publish v{skill.version}
                </Button>
              )}
              <Button variant="danger" onClick={() => void remove()} aria-label="Delete skill">
                <Trash2 />
              </Button>
            </>
          ) : undefined
        }
      />

      <WithRail
        rail={
          skill ? (
            <DetailBlock title="Details">
              <DetailRow label="Status">
                {skill.builtin ? (
                  <Badge>Built in</Badge>
                ) : (
                  <Badge tone={skill.published_version > 0 ? "success" : "neutral"}>
                    {skill.published_version > 0 ? `Published v${skill.published_version}` : "Draft"}
                  </Badge>
                )}
              </DetailRow>
              <DetailRow label="Latest">v{skill.version}</DetailRow>
              <DetailRow label="Published">
                {skill.published_version > 0 ? `v${skill.published_version}` : "Not published"}
              </DetailRow>
              <DetailRow label="Scope">
                {skill.builtin ? "Built-in" : skill.mine ? "Workspace" : "Shared"}
              </DetailRow>
            </DetailBlock>
          ) : (
            <DetailBlock title="Format">
              <p className="text-xs leading-relaxed text-muted">
                Start with YAML front matter containing <code className="font-mono">name</code> and{" "}
                <code className="font-mono">description</code>, followed by markdown instructions.
              </p>
            </DetailBlock>
          )
        }
      >
        <Section title="SKILL.md">
          <div className="space-y-3">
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
                <Button
                  variant="primary"
                  disabled={busy || !markdown.trim() || markdown === skill?.markdown}
                  onClick={() => void save()}
                >
                  {creating ? "Create skill" : "Save new version"}
                </Button>
              </div>
            )}
          </div>
        </Section>
      </WithRail>
    </Body>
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
      const res = await api.GET("/api/v1/workspaces/{ws}/skills", {
        params: { path: { ws: workspace } },
      });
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
      key: "version",
      header: "Version",
      cell: (s) => <span className="text-xs text-muted">v{s.version}</span>,
    },
    {
      key: "status",
      header: "Status",
      cell: (s) =>
        s.builtin ? (
          <Badge>Built in</Badge>
        ) : (
          <Badge tone={s.published_version > 0 ? "success" : "neutral"}>
            {s.published_version > 0 ? `v${s.published_version}` : "Draft"}
          </Badge>
        ),
    },
  ];

  return (
    <Page
      title="Skills"
      subtitle="Reusable instructions and judgement calls that workspace agents can attach."
      actions={
        <Button
          variant="primary"
          onClick={() => router.push(`/skills?name=${encodeURIComponent(NEW)}`)}
        >
          <Plus />
          <span>New skill</span>
        </Button>
      }
    >
      {skills === null ? (
        <p className="text-sm text-muted">Loading skills…</p>
      ) : skills.length === 0 ? (
        <PageEmpty
          icon={GraduationCap}
          title="No skills yet"
          action={
            <Button
              variant="primary"
              onClick={() => router.push(`/skills?name=${encodeURIComponent(NEW)}`)}
            >
              <Plus /> New skill
            </Button>
          }
        >
          Create a skill to share reusable instructions with agents.
        </PageEmpty>
      ) : (
        <DataTable
          rows={skills}
          columns={columns}
          rowKey={(s) => s.name}
          onOpen={(s) => router.push(`/skills?name=${encodeURIComponent(s.name)}`)}
        />
      )}
    </Page>
  );
}
