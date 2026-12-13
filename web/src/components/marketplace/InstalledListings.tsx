import { type ReactNode } from "react";
import { LoadError } from "@/src/components/LoadError";
import { ConnectionList } from "@/src/components/connections/ConnectionList";
import { SkillList, useWorkspaceSkills } from "@/src/components/skills/SkillList";
import { Button } from "@/src/design";
import { type Installed, type Listing } from "@/src/lib/api";
import { inMarketTab, type MarketTab } from "./installLogic";
import { Logo } from "./Logo";
import { Switch } from "./Switch";
import { type Marketplace } from "./useMarketplace";
import { TABS, words } from "./catalog";

interface InstalledProps {
  market: Marketplace;
  tab: MarketTab;
  /** What is typed in the search, in small letters. */
  query: string;
  filtered: boolean;
  matches: (item: Listing) => boolean;
  onDiscover: () => void;
}

/** What is in use: the connectors and skills of the workspace, and what the person added from the catalog. */
export function InstalledListings(props: InstalledProps) {
  if (props.tab === "connectors") return <WorkspaceConnectors {...props} />;
  if (props.tab === "skills") return <Skills {...props} />;
  return <FromCatalog {...props} fallback={<Nothing {...props} />} />;
}

const has = (query: string, ...texts: string[]) => texts.some((text) => text.toLowerCase().includes(query));

function WorkspaceConnectors(props: InstalledProps) {
  const { connections, kinds, loading, error, reload } = props.market.connecting.connected;
  const shown = connections.filter((c) => has(props.query, c.name, c.kind));
  if (error) return <LoadError message={error} retry={reload} />;
  if (loading && connections.length === 0) return <p className="text-sm text-muted">Loading…</p>;
  if (shown.length === 0) return <Nothing {...props} />;
  return <ConnectionList connections={shown} kinds={kinds} reload={reload} />;
}

function Skills(props: InstalledProps) {
  const { skills, loading, error, reload } = useWorkspaceSkills(true);
  const shown = skills.filter((s) => has(props.query, s.name, s.description));
  if (error) return <LoadError message={error} retry={reload} />;
  if (loading && skills.length === 0) return <p className="text-sm text-muted">Loading…</p>;
  return (
    <div className="flex flex-col gap-6">
      {shown.length > 0 && (
        <Group title="Made in this workspace" hint="Agents of this workspace can be given them.">
          <SkillList skills={shown} />
        </Group>
      )}
      <FromCatalog
        {...props}
        heading={{ title: "From Loamz", hint: "The plain assistant uses the ones you turn on." }}
        fallback={shown.length === 0 && <Nothing {...props} />}
      />
    </div>
  );
}

function FromCatalog({
  market,
  tab,
  matches,
  heading,
  fallback,
}: InstalledProps & { heading?: { title: string; hint: string }; fallback: ReactNode }) {
  const { all, installed, open, busy, toggle } = market;
  const items = installed
    .map((state) => ({ state, item: all.find((i) => i.id === state.id) }))
    .filter(
      (x): x is { state: Installed; item: Listing } =>
        !!x.item && inMarketTab(x.item, tab) && matches(x.item),
    );
  if (items.length === 0) return fallback;
  const rows = (
    <ul className="space-y-0.5">
      {items.map(({ state, item }) => (
        <li key={item.id} className="flex items-center gap-3 rounded-md px-2 py-2.5 hover:bg-card-hover">
          <button
            type="button"
            aria-label={`${item.name}, manage`}
            onClick={() => open(item)}
            className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit"
          >
            <Logo item={item} />
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium text-foreground">{item.name}</span>
              <span className="block truncate text-xs text-muted">{state.enabled ? "On" : "Off"}</span>
            </span>
          </button>
          <Switch
            checked={state.enabled}
            label={`${state.enabled ? "Turn off" : "Turn on"} ${item.name}`}
            disabled={busy}
            onChange={(on) => toggle(item.id, on)}
          />
        </li>
      ))}
    </ul>
  );
  return heading ? <Group {...heading}>{rows}</Group> : rows;
}

function Group({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
  return (
    <section>
      <h2 className="px-2 text-sm font-semibold">{title}</h2>
      <p className="mb-2 px-2 text-xs text-muted">{hint}</p>
      {children}
    </section>
  );
}

function Nothing({ tab, filtered, onDiscover }: InstalledProps) {
  return (
    <div className="py-16 text-center">
      <p className="text-sm text-muted">{filtered ? words[tab].none : words[tab].empty}</p>
      <Button className="mt-3" onClick={onDiscover}>
        Discover {TABS.find((t) => t.id === tab)?.label.toLowerCase()}
      </Button>
    </div>
  );
}
