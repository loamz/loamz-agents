import { useCallback, useState } from "react";
import { ChevronRight, Plus, Globe } from "lucide-react";
import { Button, Dialog, DialogContent, DialogFooter, Input, PageEmpty } from "@/src/design";
import type { AgentDetail } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";
import { LoadError } from "../LoadError";
import { useDeploymentApi, type DeploymentApi, type Deployment } from "./api";
import { useAction, useDeploymentRead } from "./useDeployment";
import { DeploymentDetail, StateBadge } from "./DeploymentDetail";

export function DeploymentsTab({ agent }: { agent: AgentDetail }) {
  const api = useDeploymentApi();
  const { workspace, isWorkspaceAdmin } = useAuth();
  if (!api) return null;
  return (
    <Deployments
      key={JSON.stringify([workspace, agent.id])}
      agent={agent}
      api={api}
      canCreate={agent.mine || isWorkspaceAdmin}
    />
  );
}

interface Props {
  agent: AgentDetail;
  api: DeploymentApi;
  canCreate: boolean;
}

function Deployments({ agent, api, canCreate }: Props) {
  const [id, setId] = useState<string>();
  const [creating, setCreating] = useState(false);
  const list = useDeploymentRead(useCallback(() => api.list(agent.id), [agent.id, api]));
  if (id)
    return (
      <DeploymentDetail
        api={api}
        id={id}
        agent={agent}
        back={() => {
          setId(undefined);
          void list.reload();
        }}
      />
    );
  if (list.error) return <LoadError message={list.error} retry={list.reload} />;
  if (!list.data || list.loading) return <p role="status">Loading deployments…</p>;
  const create = canCreate ? (
    <Button variant="primary" onClick={() => setCreating(true)}>
      <Plus />
      New deployment
    </Button>
  ) : null;
  return (
    <>
      {list.data.items.length ? (
        <section className="space-y-3">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold">Deployments</h2>
            {create}
          </div>
          <ul className="divide-y divide-border rounded-xl border border-border">
            {list.data.items.map((item) => (
              <li
                className="flex flex-wrap items-center gap-x-4 gap-y-1 px-3 py-2 hover:bg-card-hover"
                key={item.id}
              >
                <button
                  onClick={() => setId(item.id)}
                  className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 py-1 text-left text-sm"
                >
                  <ChevronRight className="shrink-0 text-muted" />
                  <span className="truncate font-medium">{item.name}</span>
                  <span className="text-xs text-muted">
                    {item.access ? "v" + item.access.version : "Unapproved"}
                  </span>
                  <StateBadge deployment={item} />
                </button>
                {item.allowed.usage && <Today api={api} id={item.id} />}
              </li>
            ))}
          </ul>
        </section>
      ) : (
        <PageEmpty icon={Globe} title="No deployments yet" action={create}>
          Connect a version of this agent to your own app.
        </PageEmpty>
      )}
      {creating && (
        <CreateDeployment
          api={api}
          agent={agent}
          close={() => setCreating(false)}
          open={(id) => {
            setCreating(false);
            setId(id);
          }}
        />
      )}
    </>
  );
}

function Today({ api, id }: { api: DeploymentApi; id: string }) {
  const result = useDeploymentRead(useCallback(() => api.usage(id, 1), [api, id]));
  if (result.error) return <LoadError message={result.error} retry={result.reload} />;
  return (
    <span className="text-xs tabular-nums text-muted">
      {result.data ? result.data.today.tokens.toLocaleString() + " tokens today" : "Loading usage…"}
    </span>
  );
}

function CreateDeployment({
  api,
  agent,
  close,
  open,
}: {
  api: DeploymentApi;
  agent: AgentDetail;
  close: () => void;
  open: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const { busy, run } = useAction();
  return (
    <Dialog
      open
      onOpenChange={(value) => {
        if (!value && !busy) close();
      }}
    >
      <DialogContent
        title="New deployment"
        description="An administrator approves the version and access before it can go live."
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => open((await api.create(agent.id, name.trim())).id));
          }}
        >
          <label className="space-y-1 text-xs font-medium">
            Name
            <Input
              required
              maxLength={80}
              placeholder="Customer portal"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <DialogFooter>
            <Button disabled={busy} onClick={close}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!name.trim() || busy}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
