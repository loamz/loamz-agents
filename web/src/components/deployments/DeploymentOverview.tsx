import { useState } from "react";
import { Button, Input, SettingGroup, SettingRow, confirmAction, toast } from "@/src/design";
import { formatTime } from "@/src/lib/api";
import type { DetailProps } from "./useDeployment";
import { CopyValue } from "./CopyValue";

type Props = DetailProps & { endpoint: string; back: () => void; review: () => void };
const reasons: Record<string, string> = {
  switched_off: "Switched off",
  access_withdrawn: "Access withdrawn",
  agent_deleted: "Agent deleted",
};

export function DeploymentOverview({ deployment, actions, endpoint, back, review }: Props) {
  const { id, access, allowed, off_reason } = deployment;
  const { api, busy, save } = actions;
  const [name, setName] = useState(deployment.name);
  const on = deployment.state === "on";
  async function toggle() {
    if (
      on &&
      !(await confirmAction({
        title: "Switch off " + deployment.name + "?",
        description: "Running and queued answers will stop. Conversations will be kept.",
        confirmLabel: "Switch off",
        danger: true,
      }))
    )
      return;
    await save(() => api.update(id, { on: !on }), on ? "Deployment switched off" : "Deployment switched on");
  }
  return (
    <div className="space-y-5">
      <div className="space-y-1.5">
        <h3 className="text-sm font-semibold">AG-UI endpoint</h3>
        <CopyValue value={endpoint} label="endpoint" />
      </div>
      <SettingGroup title="Deployment">
        <SettingRow
          label={on ? "Serving customers" : (reasons[off_reason ?? ""] ?? "Waiting for approval")}
          description={
            access
              ? "New answers use v" +
                access.version +
                ". Publishing a new version leaves this deployment unchanged."
              : "An administrator must approve a version before this deployment can be switched on."
          }
        >
          {allowed.change && (
            <Button
              variant={on ? "secondary" : "primary"}
              disabled={busy || !access || off_reason === "agent_deleted"}
              onClick={toggle}
            >
              {on ? "Switch off" : "Switch on"}
            </Button>
          )}
        </SettingRow>
        <SettingRow
          label="Version and access"
          description={
            access
              ? "Approved by " + access.approved_by + " · " + formatTime(access.approved_ms)
              : "No access granted"
          }
        >
          <Button onClick={review}>{allowed.approve ? "Review access" : "View access"}</Button>
        </SettingRow>
        {allowed.change && (
          <form
            className="flex flex-wrap items-end gap-2 p-4"
            onSubmit={(event) => {
              event.preventDefault();
              void save(() => api.update(id, { name: name.trim() }), "Deployment renamed");
            }}
          >
            <label className="min-w-0 flex-1 basis-48 space-y-1 text-xs font-medium">
              Name
              <Input value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
            </label>
            <Button type="submit" disabled={busy || !name.trim() || name.trim() === deployment.name}>
              Rename
            </Button>
          </form>
        )}
      </SettingGroup>
      {allowed.delete && <Removal deployment={deployment} actions={actions} back={back} />}
    </div>
  );
}

function Removal({ deployment, actions, back }: DetailProps & { back: () => void }) {
  const [user, setUser] = useState("");
  const { id, name } = deployment;
  const { api, run, busy } = actions;
  async function erase() {
    const customer = user.trim();
    if (
      !(await confirmAction({
        title: "Erase conversations for " + customer + "?",
        description: "All their conversations in this deployment will be permanently deleted.",
        danger: true,
        confirmLabel: "Erase conversations",
      }))
    )
      return;
    await run(async () => {
      const result = await api.erase(id, customer);
      setUser("");
      toast.success("Conversations erased · " + result.conversations);
    });
  }
  async function remove() {
    if (
      !(await confirmAction({
        title: "Delete " + name + "?",
        description: "All keys and customer conversations will be permanently deleted. Usage stays counted.",
        danger: true,
        confirmLabel: "Delete deployment",
      }))
    )
      return;
    await run(async () => {
      await api.remove(id);
      back();
      toast.success("Deployment deleted");
    });
  }
  return (
    <SettingGroup title="Remove data">
      <div className="flex flex-wrap items-end gap-2 p-4">
        <label className="min-w-0 flex-1 basis-48 space-y-1 text-xs font-medium">
          Customer ID
          <Input placeholder="ID from your app" value={user} onChange={(e) => setUser(e.target.value)} />
        </label>
        <Button disabled={busy || !user.trim()} variant="danger" onClick={erase}>
          Erase conversations
        </Button>
      </div>
      <SettingRow label="Delete deployment" description="Removes keys and conversations for every customer.">
        <Button disabled={busy} variant="danger" onClick={remove}>
          Delete deployment
        </Button>
      </SettingRow>
    </SettingGroup>
  );
}
