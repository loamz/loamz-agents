import { useState } from "react";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  SettingGroup,
  SettingRow,
  confirmAction,
  toast,
} from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { formatTime } from "@/src/lib/api";
import type { DetailProps } from "./useDeployment";
import { CopyValue } from "./CopyValue";

export function DeploymentKeys({ deployment, actions }: DetailProps) {
  const { serverMe } = useAuth();
  const [secret, setSecret] = useState("");
  const { keys, id } = deployment;
  const { api, run, busy, reload } = actions;
  function create() {
    return run(async () => {
      const issued = await api.addKey(id);
      setSecret(issued.key);
      const { id: keyId, created_ms, last4 } = issued;
      actions.setData({
        ...deployment,
        keys: [...keys, { id: keyId, created_ms, last4, created_by: serverMe?.subject ?? "", last_used_ms: 0 }],
      });
    });
  }
  async function revoke(key: string, last4: string) {
    if (
      !(await confirmAction({
        title: "Revoke key ending in " + last4 + "?",
        description: "Requests using this key will be refused. Switch your app to another key first.",
        confirmLabel: "Revoke key",
        danger: true,
      }))
    )
      return;
    await run(async () => {
      await api.revoke(id, key);
      toast.success("Key revoked");
      await reload();
    });
  }
  return (
    <>
      <SettingGroup
        title="API keys"
        description="Keep keys on your server. You can have two so you can rotate without downtime."
      >
        {keys.map((key) => (
          <SettingRow
            key={key.id}
            label={"•••• " + key.last4}
            description={
              "Created " +
              formatTime(key.created_ms) +
              " · " +
              (key.last_used_ms ? "Last used " + formatTime(key.last_used_ms) : "Never used")
            }
          >
            <Button variant="danger" disabled={busy} onClick={() => revoke(key.id, key.last4)}>
              Revoke
            </Button>
          </SettingRow>
        ))}
        <SettingRow label={keys.length + " of 2 keys"}>
          <Button disabled={busy || keys.length >= 2} onClick={create}>
            Create key
          </Button>
        </SettingRow>
      </SettingGroup>
      <Dialog
        open={!!secret}
        onOpenChange={(open) => {
          if (!open) setSecret("");
        }}
      >
        <DialogContent
          title="Save your API key"
          description="This is the only time you can copy it. Keep it on your app’s server. Never include it in browser code."
        >
          <CopyValue value={secret} label="API key" />
          <DialogFooter>
            <Button variant="primary" onClick={() => setSecret("")}>
              Done
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
