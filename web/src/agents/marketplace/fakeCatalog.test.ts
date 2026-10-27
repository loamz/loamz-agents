import { describe, expect, it } from "vitest";
import { catalog, FakeMarketplaceApi, filterCatalog } from "./fakeCatalog";

describe("marketplace catalog", () => {
  it("searches case insensitively and combines kind and category filters", () => {
    expect(filterCatalog(catalog, { text: " DATA ", kind: "Skill", category: "Data and files" }).map((v) => v.id)).toEqual(["analysis"]);
    expect(filterCatalog(catalog, { text: "no such item" })).toEqual([]);
  });
  it("sorts by name, popularity, trend and date without changing the source", () => {
    const before = catalog.map((v) => v.id);
    for (const [sort, key] of [["Most popular", "installs"], ["Trending", "trending"], ["Newest", "addedAt"]] as const) {
      const result = filterCatalog(catalog, { sort });
      expect(result.every((v, i) => i === 0 || result[i - 1]![key] >= v[key])).toBe(true);
    }
    const names = filterCatalog(catalog, { sort: "A to Z" }).map((v) => v.name);
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
    expect(catalog.map((v) => v.id)).toEqual(before);
  });
  it("keeps permission and enabled changes isolated and refuses unavailable connectors", async () => {
    const api = new FakeMarketplaceApi();
    await expect(api.install("drive", { read: "allow", write: "ask" })).rejects.toThrow("not available");
    await expect(api.install("files", { read: "allow" })).rejects.toThrow();
    await api.install("files", { read: "block", write: "block", delete: "block" });
    await api.setEnabled("files", false);
    await api.setPermissions("files", { read: "ask", write: "block", delete: "block" });
    const saved = await api.installs();
    expect(saved[0]).toEqual({ id: "files", enabled: false, permissions: { read: "ask", write: "block", delete: "block" } });
    saved[0]!.permissions.read = "allow";
    expect((await api.installs())[0]!.permissions.read).toBe("ask");
    await api.remove("files"); expect(await api.installs()).toEqual([]);
  });
});
