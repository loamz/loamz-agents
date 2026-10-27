import { lazy, Suspense, type ComponentType } from "react";

/** A stand-in for `next/dynamic`: loads a component on first use. */
export default function dynamic<P extends object>(load: () => Promise<{ default: ComponentType<P> } | ComponentType<P>>, options?: { ssr?: boolean; loading?: () => React.ReactNode }) {
  const Lazy = lazy(async () => { const m = await load(); return "default" in (m as object) ? (m as { default: ComponentType<P> }) : { default: m as ComponentType<P> }; });
  return function Dynamic(props: P) {
    return <Suspense fallback={options?.loading?.() ?? null}><Lazy {...(props as P & React.JSX.IntrinsicAttributes)} /></Suspense>;
  };
}
