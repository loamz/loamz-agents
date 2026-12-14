import { Check, Plus } from "lucide-react";
import { Button } from "@/src/design";
import { type Listing } from "@/src/lib/api";
import { type MarketTab } from "./installLogic";
import { Logo, TrustMark } from "./Logo";
import { type Marketplace } from "./useMarketplace";
import { words } from "./catalog";

// As many columns as fit. Each may shrink below its longest line, so a long tagline is cut off instead of widening a phone's page.
const grid = "grid grid-cols-[repeat(auto-fill,minmax(min(20rem,100%),1fr))] gap-x-6 gap-y-1";

function ListingRow({
  item,
  added,
  onOpen,
  onAdd,
}: {
  item: Listing;
  added: boolean;
  onOpen: () => void;
  onAdd: () => void;
}) {
  return (
    <li className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-card-hover">
      <button
        type="button"
        onClick={onOpen}
        aria-label={item.name}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent p-0 text-left text-inherit"
      >
        <Logo item={item} />
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">
            {item.name}
            <TrustMark item={item} />
          </span>
          <span className="block truncate text-xs text-muted">{item.tagline}</span>
        </span>
      </button>
      {added ? (
        <span
          role="img"
          aria-label={`${item.name} is ${item.kind === "connector" ? "connected" : "added"}`}
          className="grid size-control-md shrink-0 place-items-center text-muted"
        >
          <Check size={18} />
        </span>
      ) : (
        <Button
          size="icon"
          variant="secondary"
          aria-label={`${item.kind === "connector" ? "Connect" : "Add"} ${item.name}`}
          onClick={onAdd}
        >
          <Plus size={18} />
        </Button>
      )}
    </li>
  );
}

interface DiscoverProps {
  market: Marketplace;
  tab: MarketTab;
  pool: Listing[];
}
export function DiscoverListings({ market, tab, pool }: DiscoverProps) {
  const { loading, isAdded, open, add } = market;
  const rows = (items: Listing[]) => (
    <ul className={grid}>
      {items.map((item) => (
        <ListingRow
          key={item.id}
          item={item}
          added={isAdded(item)}
          onOpen={() => open(item)}
          onAdd={() => add(item)}
        />
      ))}
    </ul>
  );

  if (loading) {
    return (
      <p aria-busy="true" className="py-12 text-center text-sm text-muted">
        Loading…
      </p>
    );
  }
  if (pool.length === 0) {
    return <p className="py-16 text-center text-sm text-muted">{words[tab].none}</p>;
  }
  if (tab === "connectors") {
    return <Connectors pool={pool} rows={rows} />;
  }
  if (tab === "plugins") {
    return (
      <>
        {sectionHeading("Bundles", "Skills and connectors that work together, added in one go.")}
        {rows(pool)}
      </>
    );
  }
  return (
    <>
      {sectionHeading("Built in", BUILT_IN[tab])}
      {rows(pool)}
    </>
  );
}

const BUILT_IN = {
  agents: "Templates from Loamz.",
  skills: "Skills from Loamz.",
  tools: "The plain assistant uses the ones you add.",
};

const sectionHeading = (title: string, hint?: string) => (
  <div className="mb-1 mt-6 px-2 first:mt-0">
    <h2 className="text-sm font-semibold">{title}</h2>
    {hint && <p className="text-xs text-muted">{hint}</p>}
  </div>
);

function Connectors({ pool, rows }: { pool: Listing[]; rows: (items: Listing[]) => React.ReactNode }) {
  const openServices = pool.filter((i) => i.permissions.every((p) => p.group === "read"));
  const apps = pool.filter((i) => !openServices.includes(i));
  return (
    <>
      {openServices.length > 0 && (
        <>
          {sectionHeading("Open services", "They only read. What you ask is sent to the service.")}
          {rows(openServices)}
        </>
      )}
      {apps.length > 0 && (
        <>
          {sectionHeading("Apps", "They read and change things in an account of yours, with its access token.")}
          {rows(apps)}
        </>
      )}
    </>
  );
}
