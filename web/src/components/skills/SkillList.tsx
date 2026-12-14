import { useCallback, useState } from "react";
import { GraduationCap } from "lucide-react";
import { Badge, DataTable, type Column } from "@/src/design";
import { type SkillSummary } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";
import { useRouter } from "@/src/lib/router";
import { requireData, useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

export const skillAddress = (name: string) => `/marketplace/skill?name=${encodeURIComponent(name)}`;

/** The skills people of this workspace wrote. Those that come with Loamz are in the catalog. */
export function useWorkspaceSkills(wanted: boolean) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [skills, setSkills] = useState<SkillSummary[]>([]);
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const result = await api.GET("/api/v1/workspaces/{ws}/skills", { params: { path: { ws: workspace } } });
      if (isCurrent())
        setSkills(requireData(result, "Could not load skills").items.filter((s) => !s.builtin));
    },
    [api, workspace],
  );
  const { loading, error, reload } = useWorkspaceLoad(!!api && wanted, read);
  return { skills, loading, error, reload };
}

const columns: Column<SkillSummary>[] = [
  {
    key: "name",
    header: "Skill",
    cell: (s) => (
      <span className="flex items-center gap-2 font-medium text-foreground">
        <GraduationCap className="shrink-0 text-muted" />
        {s.name}
      </span>
    ),
  },
  {
    key: "description",
    header: "When it is used",
    width: "fill",
    cell: (s) => <span className="text-xs text-muted">{s.description}</span>,
  },
  { key: "version", header: "Version", cell: (s) => <span className="text-xs text-muted">v{s.version}</span> },
  {
    key: "status",
    header: "Status",
    cell: (s) => (
      <Badge tone={s.published_version > 0 ? "success" : "neutral"}>
        {s.published_version > 0 ? `Published v${s.published_version}` : "Draft"}
      </Badge>
    ),
  },
];

export function SkillList({ skills }: { skills: SkillSummary[] }) {
  const router = useRouter();
  return (
    <DataTable
      rows={skills}
      columns={columns}
      rowKey={(s) => s.name}
      onOpen={(s) => router.push(skillAddress(s.name))}
    />
  );
}
