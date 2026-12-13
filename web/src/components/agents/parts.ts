/** The parts of connections that an agent was given, under the prefix of the connection's tools. */
type Parts = Readonly<Record<string, readonly string[]>> | undefined;

export function partsCount(parts: Parts): number {
  return Object.values(parts ?? {}).reduce((count, ids) => count + ids.length, 0);
}

/** `loamz-data: sales, hr`; empty when it was given none. */
export function partsText(parts: Parts): string {
  const given = Object.entries(parts ?? {}).filter(([, ids]) => ids.length > 0);
  return given.map(([connection, ids]) => `${connection}: ${ids.join(", ")}`).join(" · ");
}
