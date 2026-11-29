"use client";

import { useEffect, useState } from "react";
import { BookOpen, Database, Wrench } from "lucide-react";
import { Button, Checkbox, Input, Textarea } from "@/src/design";
import {
  fetchDataCatalogs,
  type CollectionView,
  type DataSecurable,
  type ToolView,
} from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export interface AgentFormValues {
  name: string;
  instructions: string;
  tools: string[];
  catalogs: string[];
  knowledge: string[];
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

  const [availableTools, setAvailableTools] = useState<ToolView[]>([]);
  const [availableCollections, setAvailableCollections] = useState<CollectionView[]>([]);
  const [availableCatalogs, setAvailableCatalogs] = useState<DataSecurable[]>([]);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  useEffect(() => {
    setName(initial.name);
    setInstructions(initial.instructions);
    setTools(initial.tools);
    setCatalogs(initial.catalogs);
    setKnowledge(initial.knowledge);
  }, [initial]);

  useEffect(() => {
    if (!api || !token) return;
    let cancelled = false;

    void (async () => {
      const [tRes, kRes] = await Promise.all([
        api.GET("/api/v1/workspaces/{ws}/tools", { params: { path: { ws: workspace } } }),
        api.GET("/api/v1/workspaces/{ws}/collections", { params: { path: { ws: workspace } } }),
      ]);
      if (!cancelled) {
        if (tRes.data) setAvailableTools(tRes.data.items);
        if (kRes.data) setAvailableCollections(kRes.data);
      }
    })();

    if (!standalone) {
      void (async () => {
        try {
          const cats = await fetchDataCatalogs(workspace, token);
          if (!cancelled) {
            setAvailableCatalogs(cats);
            setCatalogError(null);
          }
        } catch (err) {
          if (!cancelled) {
            setCatalogError(err instanceof Error ? err.message : "Could not load catalogs");
          }
        }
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
    });
  };

  return (
    <form onSubmit={handleSubmit} className="space-y-6">
      {nameEditable && (
        <div className="space-y-1.5">
          <label className="block text-xs font-medium text-foreground">Name</label>
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="e.g. Sales analyst"
            required
          />
          <p className="text-2xs text-muted">Unique in this workspace.</p>
        </div>
      )}

      <div className="space-y-1.5">
        <label className="block text-xs font-medium text-foreground">Instructions</label>
        <Textarea
          value={instructions}
          onChange={(e) => setInstructions(e.target.value)}
          placeholder="Describe what the agent does, how it should answer, and any constraints…"
          rows={6}
          required
        />
      </div>

      <div className="space-y-2">
        <div className="flex items-center gap-2 text-xs font-medium text-foreground">
          <Wrench className="text-muted" />
          <span>Tools</span>
        </div>
        {availableTools.length === 0 ? (
          <p className="rounded-lg border border-border bg-surface px-3 py-2 text-xs text-muted">
            No tools available in this workspace.
          </p>
        ) : (
          <div className="divide-y divide-border rounded-lg border border-border bg-card">
            {availableTools.map((t) => {
              const checked = tools.includes(t.name);
              return (
                <div key={t.name} className="px-3 py-2.5 transition-colors hover:bg-card-hover">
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
      </div>

      <div className="space-y-2">
        <div className="flex items-center gap-2 text-xs font-medium text-foreground">
          <BookOpen className="text-muted" />
          <span>Knowledge</span>
        </div>
        <p className="text-2xs text-muted">
          {knowledge.length === 0
            ? "No collections ticked — this agent searches no knowledge."
            : `${knowledge.length} collection${knowledge.length === 1 ? "" : "s"} selected.`}
        </p>
        {availableCollections.length === 0 ? (
          <p className="rounded-lg border border-border bg-surface px-3 py-2 text-xs text-muted">
            No knowledge collections in workspace.
          </p>
        ) : (
          <div className="divide-y divide-border rounded-lg border border-border bg-card">
            {availableCollections.map((c) => {
              const checked = knowledge.includes(c.id);
              return (
                <div key={c.id} className="px-3 py-2.5 transition-colors hover:bg-card-hover">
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
      </div>

      {!standalone && (
        <div className="space-y-2">
          <div className="flex items-center gap-2 text-xs font-medium text-foreground">
            <Database className="text-muted" />
            <span>Data access (catalogs)</span>
          </div>
          <p className="text-2xs text-muted">
            {catalogs.length === 0
              ? "No catalogs ticked — this agent reads no data."
              : `${catalogs.length} catalog${catalogs.length === 1 ? "" : "s"} selected.`}
          </p>
          {catalogError ? (
            <p className="rounded-lg border border-border bg-surface px-3 py-2 text-xs text-muted">
              {catalogError} (You can still create the agent with no data access.)
            </p>
          ) : availableCatalogs.length === 0 ? (
            <p className="rounded-lg border border-border bg-surface px-3 py-2 text-xs text-muted">
              No catalogs found in workspace {workspace}.
            </p>
          ) : (
            <div className="divide-y divide-border rounded-lg border border-border bg-card">
              {availableCatalogs.map((c) => {
                const checked = catalogs.includes(c.id);
                return (
                  <div key={c.id} className="px-3 py-2.5 transition-colors hover:bg-card-hover">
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
        </div>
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
