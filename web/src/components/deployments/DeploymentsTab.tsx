import { useRouter, useSearchParams } from "@/src/lib/router";
import { useCallback, useState } from "react";
import { ChevronRight, Plus, Globe } from "lucide-react";
import { Button, Dialog, DialogContent, DialogFooter, Input, PageEmpty } from "@/src/design";
import type { AgentDetail } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";
import { LoadError } from "../LoadError";
import { useDeploymentApi, type DeploymentApi } from "./api";
import { useAction, useDeploymentRead } from "./useDeployment";
import { DeploymentDetail, StateBadge } from "./DeploymentDetail";

export function DeploymentsTab({ agent }: { agent: AgentDetail }) {
  const api = useDeploymentApi();
  const { workspace, isWorkspaceAdmin } = useAuth();
  const router = useRouter();
  const id = useSearchParams().get("deployment");
  const list = "/agents?" + new URLSearchParams({ id: agent.id, tab: "deployments" });
  if (!api) return null;
  if (id)
    return (
      <DeploymentDetail
        key={JSON.stringify([workspace, agent.id, id])}
        api={api}
        id={id}
        agent={agent}
        back={() => router.replace(list)}
      />
    );
  return (
    <Deployments
      key={JSON.stringify([workspace, agent.id])}
      agent={agent}
      api={api}
      canCreate={agent.mine || isWorkspaceAdmin}
      setId={(id) => router.push(list + "&deployment=" + encodeURIComponent(id))}
    />
  );
}

interface Props {
  agent: AgentDetail;
  api: DeploymentApi;
  canCreate: boolean;
  setId: (id: string) => void;
}

function Deployments({ agent, api, canCreate, setId }: Props) {
  const [creating, setCreating] = useState(false);
  const list = useDeploymentRead(useCallback(() => api.list(agent.id), [agent.id, api]));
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
                className="flex flex-col gap-x-4 gap-y-1 px-3 py-2 hover:bg-card-hover @lg:flex-row @lg:items-center"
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
        <PageEmpty icon={Globe} title="Use this agent in your app" action={create}>
          Choose a version, approve what customers can access and connect your server with an API key.
          Publishing a new draft won’t change a deployment.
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
    <span className="pl-6 text-xs tabular-nums text-muted @lg:pl-0">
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
