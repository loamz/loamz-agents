import { describe, expect, it } from "vitest";
import { DEFAULTS, readConfig } from "../lib/config";

describe("what the server tells the console", () => {
  it("is taken as said, and anything else leaves the defaults", () => {
    const said = { authority: "https://id.example.com/realms/loamz", client_id: "loamz-console", frame_origins: ["https://data.example.com", 7] };
    expect(readConfig(said)).toEqual({ authority: said.authority, clientId: "loamz-console", frameOrigins: ["https://data.example.com"] });
    for (const bad of [null, {}, "x", { authority: 1, client_id: "a" }]) expect(readConfig(bad)).toBe(DEFAULTS);
  });
});
