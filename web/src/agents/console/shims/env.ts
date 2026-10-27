/** The console reads `process.env.NEXT_PUBLIC_*` for optional branding and endpoints; in the browser build there are none. */
const g = globalThis as unknown as { process?: { env: Record<string, string | undefined> } };
g.process ??= { env: {} };
export {};
