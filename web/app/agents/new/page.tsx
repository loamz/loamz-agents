"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { toast } from "@/src/design";
import { AgentForm, type AgentFormValues } from "@/src/components/agents/AgentForm";
import { templateById } from "@/src/components/agents/templates";
import { formatProblem, type Listing } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export default function NewAgentPage() {
  return (
    <Suspense fallback={null}>
      <NewAgent />
    </Suspense>
  );
}

function NewAgent() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const template = templateById(searchParams.get("template"));
  const marketId = searchParams.get("market");
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [submitting, setSubmitting] = useState(false);
  const [marketTemplate, setMarketTemplate] = useState<Listing | null>(null);

  useEffect(() => {
    if (!api || !marketId) return;
    let cancelled = false;
    void (async () => {
      const res = await api.GET("/api/v1/workspaces/{ws}/marketplace/{item}", {
        params: { path: { ws: workspace, item: marketId } },
      });
      if (!cancelled && res.data) {
        setMarketTemplate(res.data);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [api, workspace, marketId]);

  const handleCreate = async (values: AgentFormValues) => {
    if (!api) return;
    setSubmitting(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/agents", {
        params: { path: { ws: workspace } },
        body: {
          name: values.name,
          instructions: values.instructions,
          tools: values.tools,
          catalogs: values.catalogs,
          knowledge: values.knowledge,
          skills: values.skills,
        },
      });
      if (res.error || !res.data) {
        toast.error(formatProblem(res.error, "Could not create agent"));
        return;
      }
      toast.success(`Created ${res.data.name}`);
      router.replace(`/agents/?id=${encodeURIComponent(res.data.id)}`);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <header className="flex h-12 shrink-0 items-center gap-2.5 border-b border-border px-4">
        <Link
          href="/agents/"
          aria-label="Back to Agents"
          className="flex size-8 items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
        >
          <ArrowLeft />
        </Link>
        <h1 className="text-sm font-semibold text-foreground">Create agent</h1>
      </header>
      <div className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-2xl">
          <AgentForm
            initial={{
              name: marketTemplate ? (marketTemplate.agent_name || marketTemplate.name) : (template?.name ?? ""),
              instructions: marketTemplate ? marketTemplate.instructions : (template?.instructions ?? ""),
              tools: [],
              catalogs: [],
              knowledge: [],
              skills: [],
            }}
            nameEditable={true}
            submitLabel="Create agent"
            submitting={submitting}
            onSubmit={handleCreate}
            onCancel={() => router.push("/agents/")}
          />
        </div>
      </div>
    </div>
  );
}
