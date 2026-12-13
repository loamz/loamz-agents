import { useAuth, useAgentsApi } from "@/src/lib/auth";
import { accessLabels } from "./accessLabels";
import { useCallback, useState } from "react";
import { Button, Select, Checkbox, SettingGroup, SettingRow, confirmAction } from "@/src/design";
import type { AgentDetail } from "@/src/lib/api";
import { LoadError } from "../LoadError";
import { useDeploymentRead, type DetailProps } from "./useDeployment";
import type { Proposal, Access } from "./api";
import { selection, toggle, toggleTool } from "./access";

export function DeploymentAccess({ agent, deployment, actions }: DetailProps & { agent: AgentDetail }) {
  const { id, access, allowed } = deployment;
  const [version, setVersion] = useState(access?.version ?? agent.latest_version);
  if (!allowed.approve) return <Approved access={access} />;
  const versions = Array.from(
    new Set([version, ...agent.versions.map((v) => v.version), ...(access ? [access.version] : [])]),
  );
  const withdraw = async () => {
    if (
      !(await confirmAction({
        title: "Withdraw access?",
        description: "This switches off the deployment and stops running and queued answers.",
        danger: true,
        confirmLabel: "Withdraw access",
      }))
    )
      return;
    await actions.save(() => actions.api.withdraw(id), "Access withdrawn");
  };
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-sm font-semibold">Version</h3>
        <Select
          className="w-36"
          aria-label="Version to approve"
          value={String(version)}
          onValueChange={(v) => setVersion(Number(v))}
          options={versions.map((value) => ({
            value: String(value),
            label: "v" + value + (access?.version === value ? " · Approved" : ""),
          }))}
        />
        {access && (
          <Button variant="danger" disabled={actions.busy} onClick={withdraw}>
            Withdraw access
          </Button>
        )}
      </div>
      <p className="rounded-lg border border-border bg-card p-3 text-xs">
        Every customer can see all selected data, including entire approved catalogs. Use only shared data.
      </p>
      <Review key={version} version={version} actions={actions} deployment={deployment} />
    </div>
  );
}

function Approved({ access }: { access?: Access | null }) {
  if (!access) return <p className="text-sm text-muted">Waiting for an administrator to approve access.</p>;
  const groups: Record<string, string[]> = {
    Tools: access.tools ?? [],
    "Without asking": access.no_ask ?? [],
    Knowledge: access.knowledge ?? [],
    Skills: access.skills ?? [],
  };
  return (
    <SettingGroup title={"Approved access · v" + access.version}>
      {[...Object.entries(groups), ...Object.entries(access.connections ?? {})].map(([name, items]) => (
        <SettingRow key={name} label={name} description={items.join(", ") || "None"} />
      ))}
    </SettingGroup>
  );
}

function Review({ version, deployment, actions }: DetailProps & { version: number }) {
  const { api } = actions;
  const client = useAgentsApi();
  const { workspace } = useAuth();
  const result = useDeploymentRead(
    useCallback(async () => {
      const proposal = await api.proposal(deployment.id, version);
      const labels = client ? await accessLabels(client, workspace, proposal) : new Map<string, string>();
      return { proposal, labels };
    }, [api, deployment.id, version, client, workspace]),
  );
  if (result.error) return <LoadError message={result.error} retry={result.reload} />;
  if (!result.data) return <p role="status">Loading access…</p>;
  return (
    <AccessForm
      key={deployment.access?.approved_ms ?? 0}
      proposal={result.data.proposal}
      labels={result.data.labels}
      deployment={deployment}
      actions={actions}
    />
  );
}

function AccessForm({
  proposal,
  deployment,
  actions,
  labels,
}: DetailProps & { proposal: Proposal; labels: Map<string, string> }) {
  const [access, setAccess] = useState(() => selection(proposal, deployment.access));
  const approve = async () => {
    if (
      !(await confirmAction({
        title: "Approve v" + access.version + " for " + deployment.name + "?",
        description:
          "All customers will share the selected data. New answers will use this version." +
          (access.no_ask.length
            ? " These tools can run without confirmation: " + access.no_ask.join(", ")
            : ""),
        confirmLabel: "Approve access",
      }))
    )
      return;
    await actions.save(() => actions.api.approve(deployment.id, access), "Access approved");
  };
  return (
    <>
      {proposal.tools.length > 0 && (
        <SettingGroup title="Tools">
          {proposal.tools.map((tool) => {
            const enabled = access.tools.includes(tool.name);
            return (
              <div key={tool.name} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
                <Checkbox
                  className="break-all"
                  disabled={!tool.offered}
                  checked={enabled}
                  label={tool.name}
                  onChange={() => setAccess(toggleTool(access, tool.name))}
                />
                {!tool.offered ? (
                  <span className="text-xs text-muted">{tool.why || "Unavailable"}</span>
                ) : enabled && tool.asks ? (
                  <Checkbox
                    label="Run without asking"
                    checked={access.no_ask.includes(tool.name)}
                    onChange={() => setAccess({ ...access, no_ask: toggle(access.no_ask, tool.name) })}
                  />
                ) : null}
              </div>
            );
          })}
        </SettingGroup>
      )}
      <Choices
        title="Knowledge"
        names={labels}
        prefix="knowledge"
        items={proposal.knowledge}
        chosen={access.knowledge}
        update={(knowledge) => setAccess({ ...access, knowledge })}
      />
      <Choices
        title="Skills"
        items={proposal.skills}
        chosen={access.skills}
        update={(skills) => setAccess({ ...access, skills })}
      />
      {Object.entries(proposal.connections).map(([name, parts]) => (
        <Choices
          key={name}
          names={labels}
          prefix={name}
          title={name === "loamz-data" ? "Loamz Data catalogs" : name}
          items={parts}
          chosen={access.connections[name] ?? []}
          update={(selected) =>
            setAccess({ ...access, connections: { ...access.connections, [name]: selected } })
          }
        />
      ))}
      <Button variant="primary" disabled={actions.busy} onClick={approve}>
        Approve v{access.version}
      </Button>
    </>
  );
}

function Choices({
  title,
  names,
  prefix,
  items,
  chosen,
  update,
}: {
  title: string;
  names?: Map<string, string>;
  prefix?: string;
  items: string[];
  chosen: string[];
  update: (next: string[]) => void;
}) {
  if (!items.length) return null;
  return (
    <SettingGroup title={title}>
      {items.map((item) => (
        <Checkbox
          key={item}
          label={
            names?.has(prefix + "/" + item) ? (
              <>
                {names.get(prefix + "/" + item)} <span className="font-mono text-2xs">· {item}</span>
              </>
            ) : (
              item
            )
          }
          className="break-all px-3 py-2"
          checked={chosen.includes(item)}
          onChange={() => update(toggle(chosen, item))}
        />
      ))}
    </SettingGroup>
  );
}
