import type { Access, Proposal } from "./api";

export function toggle(list: string[], name: string) {
  return list.includes(name) ? list.filter((item) => item !== name) : [...list, name];
}

// Reopening the approved version must never expand an administrator's narrower selection.
export function selection(proposal: Proposal, approved?: Access | null): Required<Access> {
  const current = proposal.version === approved?.version ? approved : null;
  const tools = proposal.tools
    .filter((tool) => tool.offered && (!current || current.tools?.includes(tool.name)))
    .map((tool) => tool.name);
  const no_ask = proposal.tools
    .filter((tool) => tool.asks && tools.includes(tool.name) && current?.no_ask?.includes(tool.name))
    .map((tool) => tool.name);
  const selected = (options: string[], saved?: string[]) =>
    current ? options.filter((value) => saved?.includes(value)) : options;
  const connections = Object.fromEntries(
    Object.entries(proposal.connections).map(([name, parts]) => [
      name,
      selected(parts, current?.connections?.[name]),
    ]),
  );
  return {
    version: proposal.version,
    tools,
    no_ask,
    connections,
    skills: selected(proposal.skills, current?.skills),
    knowledge: selected(proposal.knowledge, current?.knowledge),
  };
}

export function toggleTool(access: Required<Access>, name: string) {
  return {
    ...access,
    tools: toggle(access.tools, name),
    no_ask: access.no_ask.filter((tool) => tool !== name),
  };
}
