"use client";

import { useEffect, useState } from "react";
import { BookOpen, Database, GraduationCap, TriangleAlert, Wrench } from "lucide-react";
import { Button, Checkbox, Input, Section, Textarea } from "@/src/design";
import {
  formatProblem,
  type CatalogView,
  type CollectionView,
  type SkillSummary,
  type ToolView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { webAndPrivate } from "@/src/lib/web-risk";

export interface AgentFormValues {
  name: string;
  instructions: string;
  tools: string[];
  catalogs: string[];
  knowledge: string[];
  skills: string[];
}

export function AgentForm({
  initial,
  nameEditable,
  submitLabel,
  submitting,
  onSubmit,
  onCancel,
}: {
  initial: AgentFormValues;
  nameEditable: boolean;
  submitLabel: string;
  submitting: boolean;
  onSubmit: (values: AgentFormValues) => Promise<void> | void;
  onCancel?: () => void;
}) {
  const { token, workspace, serverMe } = useAuth();
  const api = useAgentsApi();
  const standalone = Boolean(serverMe?.standalone);

  const [name, setName] = useState(initial.name);
  const [instructions, setInstructions] = useState(initial.instructions);
  const [tools, setTools] = useState<string[]>(initial.tools);
  const [catalogs, setCatalogs] = useState<string[]>(initial.catalogs);
  const [knowledge, setKnowledge] = useState<string[]>(initial.knowledge);
  const [skills, setSkills] = useState<string[]>(initial.skills);
  const [availableSkills, setAvailableSkills] = useState<SkillSummary[]>([]);

  const [availableTools, setAvailableTools] = useState<ToolView[]>([]);
  const [availableCollections, setAvailableCollections] = useState<CollectionView[]>([]);
  const [availableCatalogs, setAvailableCatalogs] = useState<CatalogView[]>([]);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  useEffect(() => {
    if (!api || !token) return;
    let cancelled = false;

    void (async () => {
      const [tRes, kRes, sRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/tools", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/skills", { params: { path: { ws: workspace } } }),
      ]);
      if (!cancelled) {
        if (tRes.data) setAvailableTools(tRes.data.items);
        if (kRes.data) setAvailableCollections(kRes.data);
        // Only what the workspace can read can be attached.
        if (sRes.data) setAvailableSkills(sRes.data.items.filter((s) => s.builtin || s.published_version > 0));
      }
    })();

    if (!standalone) {
      void (async () => {
        const res = await api.GET("/api/v1/workspaces/{ws}/catalogs", { params: { path: { ws: workspace } } });
        if (cancelled) return;
        if (res.data) setAvailableCatalogs(res.data.items);
        setCatalogError(res.data ? null : formatProblem(res.error, "Could not load catalogs"));
      })();
    }

    return () => {
      cancelled = true;
    };
  }, [api, token, workspace, standalone]);

  const toggleItem = (list: string[], value: string, checked: boolean) =>
    checked ? (list.includes(value) ? list : [...list, value]) : list.filter((x) => x !== value);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void onSubmit({
      name: name.trim(),
      instructions: instructions.trim(),
      tools,
      catalogs: standalone ? [] : catalogs,
      knowledge,
      skills,
    });
  };

  return (
    <form onSubmit={handleSubmit} className="space-y-6">
      {nameEditable && (
        <Section title="Identity" description="Unique in this workspace.">
          <div className="space-y-1.5">
            <label className="block text-xs font-medium text-foreground">Name</label>
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="e.g. Sales analyst"
              required
            />
          </div>
        </Section>
      )}

      <Section title="Instructions" description="Describe what the agent does, how it should answer, and any constraints.">
        <Textarea
          aria-label="Instructions"
          value={instructions}
          onChange={(e) => setInstructions(e.target.value)}
          placeholder="Describe what the agent does, how it should answer, and any constraints…"
          rows={6}
          required
        />
      </Section>

      <section className="space-y-2">
        <div className="flex items-center gap-2 px-1">
          <Wrench className="text-muted" aria-hidden />
          <h2 className="text-sm font-semibold text-foreground">Tools</h2>
        </div>
        {availableTools.length === 0 ? (
          <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
            No tools available in this workspace.
          </p>
        ) : (
          <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
            {availableTools.map((t) => {
              const checked = tools.includes(t.name);
              return (
                <div key={t.name} className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover">
                  <Checkbox
                    checked={checked}
                    onChange={(e) => setTools((prev) => toggleItem(prev, t.name, e.target.checked))}
                    label={
                      <div>
                        <div className="font-mono text-xs font-medium text-foreground">{t.name}</div>
                        {t.description && (
                          <div className="mt-0.5 text-2xs text-muted">{t.description}</div>
                        )}
                      </div>
                    }
                  />
                </div>
              );
            })}
          </div>
        )}
      </section>

      {webAndPrivate(tools, knowledge, standalone ? [] : catalogs) && (
        <p role="note" className="flex items-start gap-2 rounded-xl border border-warning/40 bg-warning/10 px-4 py-3 text-xs text-foreground">
          <TriangleAlert className="shrink-0 text-warning" />
          <span>This agent can reach the web and read private material. A page or document it reads could talk it into sending that material out in a web address.</span>
        </p>
      )}

      {availableSkills.length > 0 && (
        <section className="space-y-2">
          <div className="flex items-center gap-2 px-1">
            <GraduationCap className="text-muted" aria-hidden />
            <h2 className="text-sm font-semibold text-foreground">Skills</h2>
          </div>
          <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
            {availableSkills.map((s) => (
              <div key={s.name} className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover">
                <Checkbox
                  checked={skills.includes(s.name)}
                  onChange={(e) => setSkills((prev) => toggleItem(prev, s.name, e.target.checked))}
                  label={
                    <div>
                      <div className="text-xs font-medium text-foreground">{s.name}</div>
                      <div className="mt-0.5 text-2xs text-muted">{s.description}</div>
                    </div>
                  }
                />
              </div>
            ))}
          </div>
        </section>
      )}

      <section className="space-y-2">
        <div className="px-1">
          <div className="flex items-center gap-2">
            <BookOpen className="text-muted" aria-hidden />
            <h2 className="text-sm font-semibold text-foreground">Knowledge</h2>
          </div>
          <p className="mt-0.5 text-xs text-muted">
            {knowledge.length === 0
              ? "No collections ticked — this agent searches no knowledge."
              : `${knowledge.length} collection${knowledge.length === 1 ? "" : "s"} selected.`}
          </p>
        </div>
        {availableCollections.length === 0 ? (
          <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
            No knowledge collections in workspace.
          </p>
        ) : (
          <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
            {availableCollections.map((c) => {
              const checked = knowledge.includes(c.id);
              return (
                <div key={c.id} className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover">
                  <Checkbox
                    checked={checked}
                    onChange={(e) => setKnowledge((prev) => toggleItem(prev, c.id, e.target.checked))}
                    label={
                      <div>
                        <div className="text-xs font-medium text-foreground">{c.name}</div>
                        <div className="font-mono text-2xs text-muted">{c.id}</div>
                      </div>
                    }
                  />
                </div>
              );
            })}
          </div>
        )}
      </section>

      {!standalone && (
        <section className="space-y-2">
          <div className="px-1">
            <div className="flex items-center gap-2">
              <Database className="text-muted" aria-hidden />
              <h2 className="text-sm font-semibold text-foreground">Data access (catalogs)</h2>
            </div>
            <p className="mt-0.5 text-xs text-muted">
              {catalogs.length === 0
                ? "No catalogs ticked — this agent reads no data."
                : `${catalogs.length} catalog${catalogs.length === 1 ? "" : "s"} selected.`}
            </p>
          </div>
          {catalogError ? (
            <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
              {catalogError} (You can still create the agent with no data access.)
            </p>
          ) : availableCatalogs.length === 0 ? (
            <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
              No catalogs found in workspace {workspace}.
            </p>
          ) : (
            <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
              {availableCatalogs.map((c) => {
                const checked = catalogs.includes(c.id);
                return (
                  <div key={c.id} className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover">
                    <Checkbox
                      checked={checked}
                      onChange={(e) => setCatalogs((prev) => toggleItem(prev, c.id, e.target.checked))}
                      label={
                        <div>
                          <div className="text-xs font-medium text-foreground">{c.name}</div>
                          <div className="font-mono text-2xs text-muted">{c.id}</div>
                        </div>
                      }
                    />
                  </div>
                );
              })}
            </div>
          )}
        </section>
      )}

      <div className="flex items-center justify-end gap-2 border-t border-border pt-4">
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        )}
        <Button type="submit" disabled={submitting || !instructions.trim() || (nameEditable && !name.trim())}>
          {submitting ? "Saving…" : submitLabel}
        </Button>
      </div>
    </form>
  );
}
