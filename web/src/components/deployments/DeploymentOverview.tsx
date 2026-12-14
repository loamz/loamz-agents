import { CheckCircle2, Circle } from "lucide-react";
import { useState } from "react";
import { Button, Input, SettingGroup, SettingRow, confirmAction, toast } from "@/src/design";
import { formatTime } from "@/src/lib/api";
import { usePeople } from "@/src/lib/people";
import type { DetailProps } from "./useDeployment";
import { CopyValue } from "./CopyValue";

type Props = DetailProps & { endpoint: string; back: () => void; navigate: (tab: string) => void };
const reasons: Record<string, string> = {
  switched_off: "Switched off",
  access_withdrawn: "Access withdrawn",
  agent_deleted: "Agent deleted",
};

export function DeploymentOverview({ deployment, actions, endpoint, back, navigate }: Props) {
  const { id, access, allowed, off_reason } = deployment;
  const { api, busy, save } = actions;
  const { byWhom } = usePeople();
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
  const approvedStatus = allowed.change ? "Ready to switch on" : "Approved and off";
  const reason = reasons[off_reason ?? ""] ?? (access ? approvedStatus : "Waiting for approval");
  return (
    <div className="grid items-start gap-5 @3xl:grid-cols-[minmax(0,1fr)_minmax(17rem,36%)]">
      <div className="min-w-0 space-y-4">
        <div className="flex flex-wrap items-center gap-3 rounded-xl border border-border bg-card p-4">
          <div className="flex-1 basis-52">
            <h3 className="text-sm font-semibold">{on ? "Serving v" + access?.version : reason}</h3>
            <p className="mt-1 text-xs leading-relaxed text-muted">
              {access
                ? "Approved " + byWhom(access.approved_by) + " · " + formatTime(access.approved_ms)
                : "An administrator chooses a version and the data your customers can access."}
            </p>
          </div>
          {!access && allowed.approve && (
            <Button variant="primary" onClick={() => navigate("access")}>
              Review access
            </Button>
          )}
          {access && allowed.change && off_reason !== "agent_deleted" && (
            <Button variant={on ? "secondary" : "primary"} disabled={busy} onClick={toggle}>
              {on ? "Switch off" : "Switch on"}
            </Button>
          )}
        </div>
        <div className="space-y-1.5">
          <h3 className="text-sm font-semibold">AG-UI endpoint</h3>
          <CopyValue value={endpoint} label="endpoint" />
        </div>
        {allowed.change && (
          <details className="text-sm">
            <summary className="cursor-pointer font-medium">Deployment settings</summary>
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

            {allowed.delete && <Removal deployment={deployment} actions={actions} back={back} />}
          </details>
        )}
      </div>
      <Setup deployment={deployment} navigate={navigate} />
    </div>
  );
}

function Setup({ deployment, navigate }: Pick<Props, "deployment" | "navigate">) {
  const { access, keys, state, allowed } = deployment;
  const approval = allowed.approve ? "Approve a version" : "Awaiting admin approval";
  const activation = allowed.change ? "Switch on" : "Deployment off";
  const steps = [
    {
      label: access ? "Version " + access.version + " approved" : approval,
      done: !!access,
      tab: "access",
    },
    ...(allowed.keys
      ? [{ label: keys.length ? "API key created" : "Create an API key", done: keys.length > 0, tab: "access" }]
      : []),
    { label: state === "on" ? "Deployment on" : activation, done: state === "on" },
    ...(allowed.keys
      ? [
          {
            label: keys.some((k) => k.last_used_ms) ? "First request received" : "Send a test request",
            done: keys.some((k) => k.last_used_ms),
            tab: "integration",
          },
        ]
      : []),
  ];
  return (
    <section className="rounded-xl border border-border bg-card px-4 py-3">
      <h3 className="flex items-center justify-between text-sm font-semibold">
        Setup
        <span className="text-xs font-normal text-muted">
          {steps.filter((step) => step.done).length} of {steps.length}
        </span>
      </h3>
      <ol className="my-2 space-y-1">
        {steps.map((step) => (
          <li key={step.label} className="flex items-center gap-2 py-1 text-xs">
            {step.done ? <CheckCircle2 className="text-success" /> : <Circle className="text-muted" />}
            {step.tab ? (
              <button className="cursor-pointer text-left hover:underline" onClick={() => navigate(step.tab!)}>
                {step.label}
              </button>
            ) : (
              step.label
            )}
          </li>
        ))}
      </ol>
      <p className="border-t border-border pt-3 text-xs leading-relaxed text-muted">
        Publishing a draft won’t change this deployment.{" "}
        {allowed.approve ? "Choose a new version in Access." : "An admin can approve a new version."}
      </p>
    </section>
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
