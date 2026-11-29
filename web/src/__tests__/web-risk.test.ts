import { describe, expect, it } from "vitest";
import { webAndPrivate } from "../lib/web-risk";

describe("the warning for an agent with the web and private material", () => {
  it("needs both", () => {
    expect(webAndPrivate(["web_fetch"], [], [])).toBe(false);
    expect(webAndPrivate(["search_knowledge"], ["c1"], ["cat"])).toBe(false);
    expect(webAndPrivate(["web_search"], ["c1"], [])).toBe(true);
    expect(webAndPrivate(["web_fetch", "run_python"], [], [])).toBe(true);
    expect(webAndPrivate(["web_fetch", "mcp.library.hello"], [], [])).toBe(true);
  });
});
