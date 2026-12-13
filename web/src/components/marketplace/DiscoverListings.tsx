import { Check, Plus } from "lucide-react";
import { Button } from "@/src/design";
import { type Installed, type Listing } from "@/src/lib/api";
import { type MarketTab } from "./installLogic";
import { Logo, TrustMark } from "./Logo";
import { type Marketplace } from "./useMarketplace";
import { words } from "./catalog";

// One column that may shrink below its longest line, so a long tagline is cut off instead of widening the page on a phone.
const grid = "grid grid-cols-[minmax(0,1fr)] gap-x-6 sm:grid-cols-2";

function ListingRow({
  item,
  install,
  onOpen,
  onAdd,
}: {
  item: Listing;
  install?: Installed;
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
      {install ? (
        <span
          role="img"
          aria-label={`${item.name} is added`}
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
  const { loading, findInstall, open, add } = market;
  const rows = (items: Listing[]) => (
    <ul className={grid}>
      {items.map((item) => (
        <ListingRow
          key={item.id}
          item={item}
          install={findInstall(item.id)}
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
  const hint = tab === "agents" ? "Templates from Loamz." : "Skills from Loamz.";
  return (
    <>
      {sectionHeading("Built in", hint)}
      {rows(pool)}
    </>
  );
}

const sectionHeading = (title: string, hint?: string) => (
  <div className="mb-1 mt-6 px-2 first:mt-0">
    <h2 className="text-sm font-semibold">{title}</h2>
    {hint && <p className="text-xs text-muted">{hint}</p>}
  </div>
);

function Connectors({ pool, rows }: { pool: Listing[]; rows: (items: Listing[]) => React.ReactNode }) {
  const builtIn = pool.filter((i) => i.kind === "tool");
  const outside = pool.filter((i) => i.kind === "connector");
  const openServices = outside.filter((i) => !i.needs && i.permissions.every((p) => p.group === "read"));
  const apps = outside.filter((i) => !openServices.includes(i));
  return (
    <>
      {builtIn.length > 0 && (
        <>
          {sectionHeading("Built in", "What comes with Loamz.")}
          {rows(builtIn)}
        </>
      )}
      {openServices.length > 0 && (
        <>
          {sectionHeading("Open services", "No account needed. What you ask is sent to the service.")}
          {rows(openServices)}
        </>
      )}
      {apps.length > 0 && (
        <>
          {sectionHeading("Apps", "External services and connectors.")}
          {rows(apps)}
        </>
      )}
    </>
  );
}
