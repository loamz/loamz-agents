import { useCallback, useState } from "react";
import { LoadError } from "../LoadError";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { BookOpen, GraduationCap, TriangleAlert, Wrench } from "lucide-react";
import { Button, Checkbox, Input, Section, Textarea } from "@/src/design";
import type { CollectionView, SkillSummary, ToolView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { toolPrefix, useConnections } from "@/src/lib/connections";
import { webAndPrivate } from "@/src/lib/web-risk";
import { ConnectionParts } from "./ConnectionParts";

export interface AgentFormValues {
  name: string;
  instructions: string;
  tools: string[];
  /** The parts of connections it may use, under the prefix of the connection's tools. */
  connections: Record<string, string[]>;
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
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const {
    kinds,
    connections,
    loading: loadingConnections,
    error: connectionsError,
    reload: reloadConnections,
  } = useConnections();

  const [name, setName] = useState(initial.name);
  const [instructions, setInstructions] = useState(initial.instructions);
  const [tools, setTools] = useState<string[]>(initial.tools);
  const [parts, setParts] = useState(initial.connections);
  const [knowledge, setKnowledge] = useState<string[]>(initial.knowledge);
  const [skills, setSkills] = useState<string[]>(initial.skills);
  const [availableSkills, setAvailableSkills] = useState<SkillSummary[]>([]);

  const [availableTools, setAvailableTools] = useState<ToolView[]>([]);

  const [availableCollections, setAvailableCollections] = useState<CollectionView[]>([]);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const [toolsResponse, collectionsResponse, skillsResponse] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/tools", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/skills", { params: { path: { ws: workspace } } }),
      ]);

      if (!isCurrent()) return;
      const available = requireData(toolsResponse, "Could not load tools");
      const collections = requireData(collectionsResponse, "Could not load knowledge");
      const skills = requireData(skillsResponse, "Could not load skills");
      setAvailableTools(available.items);
      setAvailableCollections(collections);
      setAvailableSkills(skills.items.filter((skill) => skill.builtin || skill.published_version > 0));
    },
    [api, workspace],
  );
  const { loading, error: loadError, reload: load } = useWorkspaceLoad(!!api, read);
  const toolsLoaded = !loading && !loadError;
  if (loadError) return <LoadError message={loadError} retry={load} />;
  const connectionsKnown = !loadingConnections && !connectionsError; // Saving before would take its data away
  const withParts = connections.flatMap((connection) => {
    const kind = kinds.find((k) => k.kind === connection.kind);
    return kind?.has_parts ? [{ connection, title: kind.title, prefix: toolPrefix(kind, connection) }] : [];
  });
  // Of a connection that was removed there is nothing to give, and the server refuses parts of it.
  const givenParts = Object.fromEntries(
    withParts.flatMap(({ prefix }) => (parts[prefix]?.length ? [[prefix, parts[prefix]]] : [])),
  );

  // A tool whose system is gone or does not answer stays in sight, so that it can be taken away.
  const missingTools = tools
    .filter((name) => !availableTools.some((t) => t.name === name))
    .map((name) => ({ name, description: "Not available now." }));
  const shownTools = [...availableTools, ...(toolsLoaded ? missingTools : [])];

  const toggleItem = (list: string[], value: string, checked: boolean) =>
    checked ? (list.includes(value) ? list : [...list, value]) : list.filter((x) => x !== value);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!connectionsKnown || !toolsLoaded) return;
    void onSubmit({
      name: name.trim(),
      instructions: instructions.trim(),
      tools,
      connections: givenParts,
      knowledge,
      skills,
    });
  };

  return (
    <form onSubmit={handleSubmit} className="@container space-y-6">
      <div className="grid gap-6 @4xl:grid-cols-2 @4xl:items-start">
        <div className="min-w-0 space-y-6">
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

          <Section
            title="Instructions"
            description="Describe what the agent does, how it should answer, and any constraints."
          >
            <Textarea
              aria-label="Instructions"
              value={instructions}
              onChange={(e) => setInstructions(e.target.value)}
              placeholder="Describe what the agent does, how it should answer, and any constraints…"
              rows={14}
              required
            />
          </Section>
        </div>

        <div className="min-w-0 space-y-6">
          <section className="space-y-2">
            <div className="flex items-center gap-2 px-1">
              <Wrench className="text-muted" aria-hidden />
              <h2 className="text-sm font-semibold text-foreground">Tools</h2>
            </div>
            {shownTools.length === 0 ? (
              <p className="rounded-xl border border-border bg-background/40 px-4 py-3 text-xs text-muted">
                No tools available in this workspace.
              </p>
            ) : (
              <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
                {shownTools.map((t) => {
                  const checked = tools.includes(t.name);
                  return (
                    <div
                      key={t.name}
                      className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover"
                    >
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

          {webAndPrivate(tools, knowledge, givenParts) && (
            <p
              role="note"
              className="flex items-start gap-2 rounded-xl border border-warning/40 bg-warning/10 px-4 py-3 text-xs text-foreground"
            >
              <TriangleAlert className="shrink-0 text-warning" />
              <span>
                This agent can reach the web and read private material. A page or document it reads could talk
                it into sending that material out in a web address.
              </span>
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
                  <div
                    key={s.name}
                    className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover"
                  >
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
                    <div
                      key={c.id}
                      className="min-h-control-md px-4 py-2 transition-colors hover:bg-card-hover"
                    >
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

          {connectionsError && <LoadError message={connectionsError} retry={reloadConnections} />}
          {withParts.map(({ connection, title, prefix }) => (
            <ConnectionParts
              key={connection.id}
              connection={connection}
              title={title}
              chosen={parts[prefix] ?? []}
              onChange={(chosen) => setParts((all) => ({ ...all, [prefix]: chosen }))}
            />
          ))}
        </div>
      </div>

      <div className="flex items-center justify-end gap-2 border-t border-border pt-4">
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        )}
        <Button
          type="submit"
          variant="primary"
          disabled={
            submitting ||
            !toolsLoaded ||
            !connectionsKnown ||
            !instructions.trim() ||
            (nameEditable && !name.trim())
          }
        >
          {submitting ? "Saving…" : submitLabel}
        </Button>
      </div>
    </form>
  );
}
