import { ArrowLeft, ExternalLink } from "lucide-react";
import { Button } from "../../design";
import { isCustom, type Install, type Listing } from "./api";
import { Logo, TrustMark, trustLabel } from "./Logo";

const groupText = { read: "Read", write: "Change", delete: "Delete" } as const;

/** One item's page, laid out like the detail pages people know from ChatGPT and Claude: who made it, what it can do, and the facts at the side. */
export function Detail({ item, install, busy, onBack, onAdd, onManage, onToggle, onRemove, onReconnect }: {
  item: Listing; install?: Install; busy: boolean; onBack: () => void; onAdd: () => void; onManage: () => void; onToggle: () => void; onRemove: () => void; onReconnect: () => void;
}) {
  const unavailable = item.kind === "Connector" && !item.configured;
  const connector = item.kind === "Connector";
  const action = unavailable ? <span className="text-sm text-muted">Coming soon</span>
    : install ? <Button variant="primary" onClick={onManage}>Manage permissions</Button>
    : <Button variant="primary" onClick={onAdd}>{connector ? "Connect" : "Add"}</Button>;
  return (
    <div className="mx-auto w-full max-w-4xl">
      <Button variant="ghost" onClick={onBack}><ArrowLeft size={16} /> Back</Button>
      <header className="mt-4 flex flex-wrap items-center gap-4">
        <Logo item={item} size={64} />
        <div className="min-w-0 flex-1">
          <h1 className="flex items-center gap-1.5 text-xl font-semibold">{item.name}<TrustMark item={item} /></h1>
          <p className="mt-0.5 text-sm text-muted">{item.tagline}</p>
        </div>
        {action}
      </header>
      {install?.connection === "attention" && (
        <div role="alert" className="mt-4 flex flex-wrap items-center gap-3 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-sm">
          <span className="flex-1">Connection needs attention. Sign in again to keep using it.</span><Button onClick={onReconnect}>Sign in again</Button>
        </div>
      )}
      <div className="mt-8 grid gap-8 md:grid-cols-[minmax(0,1fr)_16rem]">
        <div className="min-w-0">
          <p className="text-sm leading-relaxed">{item.description}</p>
          {isCustom(item) ? <p className="mt-3 text-sm text-warning">You added this yourself. Loamz has not checked it.</p>
            : item.trust === "community" && <p className="mt-3 text-sm text-warning">This is from the community. Review what it can do before adding it.</p>}
          {unavailable && <p className="mt-4 text-sm text-muted">Connecting this account is not available yet.</p>}
          <h2 className="mt-8 text-sm font-semibold">What it can do</h2>
          {item.permissions.length ? (
            <ul className="mt-2 divide-y divide-border/60 rounded-lg border border-border/60">
              {item.permissions.map((p) => (
                <li key={p.group} className="flex items-center justify-between gap-3 px-3 py-2.5 text-sm"><span>{p.label}</span><span className="text-xs text-muted">{groupText[p.group]}</span></li>
              ))}
            </ul>
          ) : <p className="mt-2 text-sm text-muted">No extra permissions needed.</p>}
          {!!item.tools?.length && (
            <>
              <h2 className="mt-8 text-sm font-semibold">Tools</h2>
              <ul className="mt-2 flex flex-wrap gap-2">{item.tools.map((t) => <li key={t} className="rounded-full border border-border/60 px-2.5 py-1 font-mono text-xs text-muted">{t}</li>)}</ul>
            </>
          )}
          {install && (
            <div className="mt-8 flex flex-wrap gap-2">
              <Button disabled={busy} onClick={onToggle}>{install.enabled ? "Turn off" : "Turn on"}</Button>
              <Button variant="danger" disabled={busy} onClick={onRemove}>{connector ? "Disconnect" : "Remove"}</Button>
            </div>
          )}
        </div>
        <aside aria-label="About this item" className="grid content-start gap-4 text-sm">
          {!isCustom(item) && <Fact label="Made by">{item.publisherUrl ? <a className="inline-flex items-center gap-1 text-foreground underline" href={item.publisherUrl} target="_blank" rel="noreferrer noopener">{item.publisher}<ExternalLink size={12} aria-hidden /></a> : item.publisher}</Fact>}
          {!isCustom(item) && <Fact label="Trust">{trustLabel(item)}</Fact>}
          <Fact label="Category">{item.category}</Fact>
          <Fact label="Who sees your text">{item.dataSeenBy.join(", ")}</Fact>
          {isCustom(item) ? <Fact label="Server"><span className="break-all">{item.mcpUrl}</span></Fact>
            : connector && <Fact label="Sign-in">You sign in on {item.publisher}'s own page</Fact>}
          {item.checkedOn && <Fact label="Last checked">{item.checkedOn}</Fact>}
          <Fact label="Version">{item.version}</Fact>
        </aside>
      </div>
    </div>
  );
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return <div><p className="text-xs uppercase tracking-wide text-muted">{label}</p><p className="mt-1">{children}</p></div>;
}
