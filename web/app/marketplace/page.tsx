import { Suspense } from "react";
import { MarketplaceWorkspace } from "@/src/components/marketplace/MarketplaceWorkspace";

export default function MarketplacePage() {
  return (
    <Suspense fallback={<div className="flex h-full items-center justify-center text-sm text-muted">Loading marketplace…</div>}>
      <MarketplaceWorkspace />
    </Suspense>
  );
}
