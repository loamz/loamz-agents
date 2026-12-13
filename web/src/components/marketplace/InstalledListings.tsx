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
  filtered: boolean;
  matches: (item: Listing) => boolean;
  onDiscover: () => void;
}
export function InstalledListings({ market, tab, filtered, matches, onDiscover }: InstalledProps) {
  const { all, installed, open, busy, toggle } = market;
  const items = installed
    .map((state) => ({ state, item: all.find((i) => i.id === state.id) }))
    .filter(
      (x): x is { state: Installed; item: Listing } => !!x.item && inMarketTab(x.item, tab) && matches(x.item),
    );
  if (items.length === 0) {
    return (
      <div className="py-16 text-center">
        <p className="text-sm text-muted">{filtered ? words[tab].none : words[tab].empty}</p>
        <Button className="mt-3" onClick={onDiscover}>
          Discover {TABS.find((t) => t.id === tab)?.label.toLowerCase()}
        </Button>
      </div>
    );
  }
  return (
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
}
