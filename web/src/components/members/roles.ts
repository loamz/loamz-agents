export const ROLES = [
  { value: "admin", label: "Admin", may: "Everything, including members, budgets and the audit trail." },
  { value: "member", label: "Member", may: "Make and use agents, skills, knowledge and workflows." },
  { value: "viewer", label: "Viewer", may: "Use what others made." },
] as const;

export type Role = (typeof ROLES)[number]["value"];

export function roleLabel(role: string): string {
  return ROLES.find((r) => r.value === role)?.label ?? role;
}
