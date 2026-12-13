import type { ReactNode } from "react";
import { ArrowLeft, ExternalLink } from "lucide-react";
import { Badge, Button, Pane } from "@/src/design";
import type { Installed, Listing } from "@/src/lib/api";
import { Logo, TrustMark, trustLabel } from "./Logo";

const groupText = { read: "Read", write: "Change", delete: "Delete" } as const;

/** One item's page: who made it, what it can do, skill instructions when applicable, and the facts at the side. */
export function Detail({
  item,
  install,
  connected,
  busy,
  error,
  onBack,
  onAdd,
  onManage,
  onToggle,
  onRemove,
}: {
  item: Listing;
  install?: Installed;
  /** For a connector: whether the workspace reaches it already. */
  connected: boolean;
  busy: boolean;
  error?: string;
  onBack: () => void;
  onAdd: () => void;
  onManage: () => void;
  onToggle: () => void;
  onRemove: () => void;
}) {
  const connector = item.kind === "connector";
  const isAgentTemplate = item.kind === "agent";
  const toolEntries = Object.entries(item.tools ?? {});
  const action = connected ? (
    <Badge tone="success">Connected</Badge>
  ) : install ? (
    <Button variant="primary" onClick={onManage}>
      Manage permissions
    </Button>
  ) : (
    <Button variant="primary" disabled={busy} onClick={onAdd}>
      {isAgentTemplate ? "Use template" : connector ? "Connect" : "Add"}
    </Button>
  );

  return (
    <Pane>
      <div>
        <Button variant="ghost" onClick={onBack}>
          <ArrowLeft size={16} /> Back
        </Button>
        <header className="mt-4 flex flex-wrap items-center gap-4">
          <Logo item={item} size={64} />
          <div className="min-w-0 flex-1">
            <h1 className="flex items-center gap-1.5 text-xl font-semibold">
              {item.name}
              <TrustMark item={item} />
            </h1>
            <p className="mt-0.5 text-sm text-muted">{item.tagline}</p>
          </div>
          {action}
        </header>
        {error && (
          <div role="alert" className="mt-4 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger">
            {error}
          </div>
        )}
        <div className="mt-8 grid gap-8 md:grid-cols-[minmax(0,1fr)_16rem]">
          <div className="min-w-0">
            <p className="text-sm leading-relaxed">{item.description}</p>
            {item.trust === "community" && (
              <p className="mt-3 text-sm text-warning">
                This is from the community. Review what it can do before adding it.
              </p>
            )}
            {item.needs && !install && (
              <p className="mt-3 text-sm text-muted">
                Requires <span className="font-mono text-xs text-foreground">{item.needs}</span> to be connected first.
              </p>
            )}
            <h2 className="mt-8 text-sm font-semibold">What it can do</h2>
            {item.permissions.length ? (
              <ul className="mt-2 divide-y divide-border/60 rounded-lg border border-border/60">
                {item.permissions.map((p) => (
                  <li key={p.group} className="flex items-center justify-between gap-3 px-3 py-2.5 text-sm">
                    <span>{p.label}</span>
                    <span className="text-xs text-muted">{groupText[p.group]}</span>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="mt-2 text-sm text-muted">No extra permissions needed.</p>
            )}
            {toolEntries.length > 0 && (
              <>
                <h2 className="mt-8 text-sm font-semibold">Tools</h2>
                <ul className="mt-2 flex flex-wrap gap-2">
                  {toolEntries.map(([toolName, group]) => (
                    <li
                      key={toolName}
                      className="inline-flex items-center gap-1.5 rounded-full border border-border/60 px-2.5 py-1 font-mono text-xs text-muted"
                    >
                      <span>{toolName}</span>
                      <span className="font-sans text-2xs uppercase tracking-wide text-muted/80">{group}</span>
                    </li>
                  ))}
                </ul>
              </>
            )}
            {item.kind === "skill" && item.instructions && (
              <>
                <h2 className="mt-8 text-sm font-semibold">Instructions</h2>
                <pre className="mt-2 max-h-96 overflow-y-auto whitespace-pre-wrap rounded-lg border border-border/60 bg-card/50 p-3 font-mono text-xs leading-relaxed text-foreground">
                  {item.instructions}
                </pre>
              </>
            )}
            {install && (
              <div className="mt-8 flex flex-wrap gap-2">
                <Button disabled={busy} onClick={onToggle}>
                  {install.enabled ? "Turn off" : "Turn on"}
                </Button>
                <Button variant="danger" disabled={busy} onClick={onRemove}>
                  Remove
                </Button>
              </div>
            )}
          </div>
          <aside aria-label="About this item" className="grid content-start gap-4 text-sm">
            {item.publisher && (
              <Fact label="Made by">
                {item.publisher_url ? (
                  <a
                    className="inline-flex items-center gap-1 text-foreground underline"
                    href={item.publisher_url}
                    target="_blank"
                    rel="noreferrer noopener"
                  >
                    {item.publisher}
                    <ExternalLink size={12} aria-hidden />
                  </a>
                ) : (
                  item.publisher
                )}
              </Fact>
            )}
            <Fact label="Trust">{trustLabel(item)}</Fact>
            <Fact label="Category">{item.category}</Fact>
            {item.data_seen_by.length > 0 && (
              <Fact label="Who sees your text">{item.data_seen_by.join(", ")}</Fact>
            )}
            {item.mcp_url && (
              <Fact label="Server">
                <span className="break-all">{item.mcp_url}</span>
              </Fact>
            )}
            {item.checked_on && <Fact label="Last checked">{item.checked_on}</Fact>}
            <Fact label="Version">{item.version}</Fact>
          </aside>
        </div>
      </div>
    </Pane>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <p className="text-xs uppercase tracking-wide text-muted">{label}</p>
      <p className="mt-1">{children}</p>
    </div>
  );
}
