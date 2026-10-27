"use client";

import { Plug } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Badge, Button, Page, PageEmpty, SettingGroup } from "../../../../design";
import { useConsoleNav } from "../../contexts/ConsoleNav";
import { Logo } from "../../../marketplace/Logo";
import { RealMarketplaceApi } from "../../../marketplace/realApi";
import type { Install, Listing } from "../../../marketplace/api";

/** The accounts this person connected through the Marketplace, with the one thing to do about each. Finding and adding more happens in the Marketplace. */
export function ConnectorsTab() {
  const nav = useConsoleNav();
  const [api] = useState(() => new RealMarketplaceApi());
  const [rows, setRows] = useState<{ item: Listing; state: Install }[] | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      const [items, installs] = await Promise.all([api.list({ kind: "Connector" }), api.installs()]);
      setRows(installs.flatMap((state) => { const item = items.find((i) => i.id === state.id); return item ? [{ item, state }] : []; }));
      setError("");
    } catch { setError("We could not load your connected accounts. Please try again."); }
  }, [api]);
  useEffect(() => { void load(); }, [load]);

  const disconnect = async (id: string) => { setBusy(id); try { await api.remove(id); await load(); } catch { setError("That could not be disconnected. Please try again."); } finally { setBusy(""); } };
  const browse = nav.openMarketplace && <Button variant="primary" onClick={nav.openMarketplace}>Browse connectors</Button>;

  return (
    <Page title="Connectors" subtitle="Accounts the assistant can use for you. It only reaches what you connect, and you can disconnect at any time.">
      <div className="w-full max-w-3xl space-y-6">
        {error && <div role="alert" className="text-sm text-danger">{error} <Button onClick={() => void load()}>Try again</Button></div>}
        {rows === null && !error ? <p aria-busy="true" className="py-10 text-center text-sm text-muted">Loading…</p>
        : rows && rows.length === 0 ? <PageEmpty icon={Plug} title="No accounts connected yet" action={browse}>Connect Notion, Todoist, Linear and more, and the assistant can work with them for you.</PageEmpty>
        : rows && (
          <SettingGroup title="Your accounts">
            {rows.map(({ item, state }) => (
              <div key={item.id} className="flex flex-wrap items-center gap-x-4 gap-y-3 px-4 py-3.5">
                <Logo item={item} />
                <div className="min-w-0 flex-1 basis-56">
                  <div className="flex flex-wrap items-center gap-2"><p className="text-sm font-medium text-foreground">{item.name}</p>
                    {state.connection === "attention" ? <Badge tone="warning">Needs attention</Badge> : <Badge tone="success">{state.enabled ? "Connected" : "Connected, off"}</Badge>}</div>
                  <p className="mt-0.5 text-xs leading-relaxed text-muted">{item.tagline}</p>
                </div>
                <Button variant="danger" disabled={busy === item.id} onClick={() => void disconnect(item.id)}>{busy === item.id ? "Disconnecting…" : "Disconnect"}</Button>
              </div>
            ))}
            {nav.openMarketplace && <div className="px-4 py-3"><Button onClick={nav.openMarketplace}>Add another in the Marketplace</Button></div>}
          </SettingGroup>
        )}
      </div>
    </Page>
  );
}
