import { useCallback, useState } from "react";
import { useWorkspaceLoad, requireData } from "@/src/lib/useWorkspaceLoad";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

const SIZE = 22;
const WIDTH = 2.5;

interface Tightest {
  hours: number;
  used: number;
  limit: number;
}

const NAMES: Record<number, string> = { 5: "5 hours", 168: "7 days", 720: "30 days" };

/**
 * The workspace's token allowance as a small ring beside the assistant picker: the limit closest to being used up
 * (green, amber from 75%, red when reached). Nothing is shown when no limit is set.
 */
export function TokenRing({ revision }: { revision: number }) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [tightest, setTightest] = useState<Tightest | null>(null);

  const read = useCallback(
    async (isCurrent: () => boolean) => {
      if (!api) return;
      const res = await api.GET("/api/v1/workspaces/{ws}/budget", { params: { path: { ws: workspace } } });
      const limited = requireData(res, "Could not load limits").windows.flatMap((w) =>
        w.limit_tokens != null ? [{ hours: w.hours, used: w.used_tokens, limit: w.limit_tokens }] : [],
      );
      limited.sort((a, b) => b.used / b.limit - a.used / a.limit);
      if (isCurrent()) setTightest(limited[0] ?? null);
    },
    [api, workspace],
  );
  const { error, reload } = useWorkspaceLoad(!!api, read, revision);
  if (error)
    return (
      <button type="button" title={error} className="text-xs text-danger" onClick={() => void reload()}>
        Limits unavailable. Try again
      </button>
    );
  if (!tightest) return null;
  const fraction = Math.min(1, tightest.used / tightest.limit);
  const radius = (SIZE - WIDTH) / 2;
  const circumference = 2 * Math.PI * radius;
  const stroke = fraction >= 1 ? "var(--danger)" : fraction >= 0.75 ? "var(--warning)" : "var(--success)";
  const label = `${tightest.used.toLocaleString()} of ${tightest.limit.toLocaleString()} tokens used over ${NAMES[tightest.hours] ?? `${tightest.hours} hours`}`;

  return (
    <span
      tabIndex={0}
      role="img"
      aria-label={label}
      title={label}
      className="flex size-9 shrink-0 items-center justify-center rounded-full"
    >
      <svg width={SIZE} height={SIZE} viewBox={`0 0 ${SIZE} ${SIZE}`} className="-rotate-90">
        <circle cx={SIZE / 2} cy={SIZE / 2} r={radius} fill="none" stroke="var(--border)" strokeWidth={WIDTH} />
        <circle
          cx={SIZE / 2}
          cy={SIZE / 2}
          r={radius}
          fill="none"
          stroke={stroke}
          strokeWidth={WIDTH}
          strokeLinecap="round"
          strokeDasharray={circumference}
          strokeDashoffset={circumference * (1 - fraction)}
        />
      </svg>
    </span>
  );
}
