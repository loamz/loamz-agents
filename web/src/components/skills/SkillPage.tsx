import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { GraduationCap, Trash2 } from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DetailBlock,
  DetailRow,
  ObjectHeader,
  Page,
  Section,
  Textarea,
  WithRail,
  confirmAction,
  toast,
} from "@/src/design";
import { formatProblem, type SkillDetail } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { NEW_SKILL } from "./newSkill";
import { skillAddress } from "./SkillList";

const TEMPLATE = `---
name: my-skill
description: When an agent should use this, in one sentence.
---

# How to do it

Write the steps, the judgement calls and the mistakes to avoid.
`;

const LIST = "/marketplace?tab=skills&show=installed";

function SkillEditor({ name }: { name: string }) {
  const router = useRouter();
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const creating = name === NEW_SKILL;
  const [skill, setSkill] = useState<SkillDetail | null>(null);
  const [markdown, setMarkdown] = useState(creating ? TEMPLATE : "");
  const [busy, setBusy] = useState(false);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/skills/{name}", {
        params: { path: { ws: workspace, name } },
      });
      if (!isCurrent()) return;
      const current = requireData(res, "Could not load the skill");
      setSkill(current);
      setMarkdown(current.markdown);
    },
    [api, workspace, name],
  );
  const { error: loadError, reload: load } = useWorkspaceLoad(!!api && !creating, read);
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
  if (loadError && !creating)
    return (
      <Page title={name} onBack={() => router.push(LIST)}>
        <LoadError message={loadError} retry={load} />
      </Page>
    );
  if (!creating && !skill) {
    return (
      <Page title={name} onBack={() => router.push(LIST)}>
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
      router.replace(skillAddress(res.data.name));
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
      () => router.replace(LIST),
    );
  };

  return (
    <Body>
      <ObjectHeader
        crumbs={[
          { label: "Skills", onClick: () => router.push(LIST) },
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

/** One skill of the workspace, or a new one. Remounted per skill, so one skill's text can never be saved onto another. */
export function SkillPage() {
  const name = useSearchParams().get("name") ?? NEW_SKILL;
  return <SkillEditor key={name} name={name} />;
}
