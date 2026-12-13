import { useCallback, useState } from "react";
import { RefreshCw } from "lucide-react";
import { Button, Input, SettingGroup } from "@/src/design";
import { LoadError } from "../LoadError";
import { useDeploymentRead, type DetailProps } from "./useDeployment";
import type { Usage } from "./api";

const day = 86400000;
const date = new Intl.DateTimeFormat(undefined, { weekday: "short", timeZone: "UTC" });

export function DeploymentUsage(props: DetailProps) {
  const { deployment } = props;
  return (
    <div className="grid items-start gap-5 @3xl:grid-cols-[minmax(0,1fr)_minmax(17rem,38%)]">
      {deployment.allowed.usage && <Activity {...props} />}
      <LimitsForm {...props} key={JSON.stringify(deployment.limits)} />
    </div>
  );
}

function Activity({ deployment, actions }: DetailProps) {
  const { api } = actions;
  const { data, loading, error, reload } = useDeploymentRead(
    useCallback(() => api.usage(deployment.id, 7), [api, deployment.id]),
  );
  if (error) return <LoadError message={error} retry={reload} />;
  if (!data) return <p role="status">Loading usage…</p>;
  const { today } = data;
  const limit = deployment.limits.tokens_per_day;
  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-semibold">
          Today <span className="font-normal text-muted">· UTC</span>
        </h3>
        <Button size="sm" variant="ghost" onClick={reload} disabled={loading}>
          <RefreshCw />
          Refresh
        </Button>
      </div>
      <dl className="grid grid-cols-3 divide-x divide-border rounded-xl border border-border bg-card py-3">
        {[
          ["Tokens", today.tokens],
          ["Messages", today.messages],
          ["Customers", today.users],
        ].map(([label, value]) => (
          <div key={label} className="min-w-0 px-2 @lg:px-4">
            <dt className="text-xs text-muted">{label}</dt>
            <dd className="mt-0.5 break-words text-lg font-semibold tabular-nums">{value.toLocaleString()}</dd>
          </div>
        ))}
      </dl>
      {limit && (
        <p className="text-xs text-muted">
          {Math.max(0, limit - today.tokens).toLocaleString()} tokens remaining today
        </p>
      )}
      <History days={data.days} />
    </section>
  );
}

function History({ days }: { days: Usage["days"] }) {
  const [midnight] = useState(() => Math.floor(Date.now() / day) * day);
  const counts = new Map(days.map((row) => [row.day_ms, row.tokens]));
  const peak = Math.max(1, ...counts.values());
  return (
    <div className="rounded-xl border border-border p-4">
      <h4 className="text-xs font-medium">Tokens over the last 7 days · UTC</h4>
      <ol className="mt-4 flex gap-1">
        {Array.from({ length: 7 }, (_, i) => {
          const timestamp = midnight - (6 - i) * day;
          const count = counts.get(timestamp) ?? 0;
          return (
            <li
              key={timestamp}
              className="flex min-w-0 flex-1 flex-col items-center gap-1 text-center text-2xs tabular-nums"
            >
              <span className="max-w-full truncate" title={count.toLocaleString()}>
                {count.toLocaleString()}
              </span>
              <div className="flex h-24 w-3/5 max-w-16 items-end rounded-t-md bg-badge">
                <div className="w-full rounded-t-md bg-accent" style={{ height: (count / peak) * 100 + "%" }} />
              </div>
              <span className="text-muted" title={new Date(timestamp).toISOString().slice(0, 10)}>
                {i === 6 ? "Today" : date.format(timestamp)}
              </span>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function LimitsForm({ deployment, actions }: DetailProps) {
  const { limits, allowed } = deployment;
  const [tokens, setTokens] = useState(String(limits.tokens_per_day ?? ""));
  const [messages, setMessages] = useState(String(limits.messages_per_user_per_hour ?? ""));
  const fields = [
    { label: "Tokens per day", value: tokens, set: setTokens },
    { label: "Messages per customer per hour", value: messages, set: setMessages },
  ];
  function submit(event: React.FormEvent) {
    event.preventDefault();
    void actions.save(
      () =>
        actions.api.limits(deployment.id, {
          tokens_per_day: tokens ? Number(tokens) : null,
          messages_per_user_per_hour: messages ? Number(messages) : null,
        }),
      "Limits saved",
    );
  }
  return (
    <SettingGroup
      title="Deployment limits"
      description={
        (allowed.limits ? "Leave a field blank for no deployment limit. " : "") +
        "The workspace budget still applies."
      }
    >
      <form onSubmit={submit} className="space-y-3 p-4">
        {fields.map((field) => (
          <label key={field.label} className="flex flex-wrap items-center justify-between gap-2 text-sm">
            {field.label}
            {allowed.limits ? (
              <Input
                className="w-40"
                type="number"
                min={1}
                max={Number.MAX_SAFE_INTEGER}
                step={1}
                placeholder="Unlimited"
                value={field.value}
                onChange={(e) => field.set(e.target.value)}
              />
            ) : (
              <span>{field.value || "Unlimited"}</span>
            )}
          </label>
        ))}
        {allowed.limits && (
          <div className="flex justify-end">
            <Button variant="primary" disabled={actions.busy} type="submit">
              Save limits
            </Button>
          </div>
        )}
      </form>
    </SettingGroup>
  );
}
