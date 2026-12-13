import { describe, expect, it } from "vitest";
import { DEFAULTS, readConfig } from "../lib/config";
import { providerName } from "../components/ConsoleShell";

describe("what the server tells the console", () => {
  it("is taken as said, and anything else leaves the defaults", () => {
    const said = { authority: "https://id.example.com/realms/loamz", client_id: "loamz-console", frame_origins: ["https://data.example.com", 7] };
    expect(readConfig(said)).toEqual({ authority: said.authority, clientId: "loamz-console", frameOrigins: ["https://data.example.com"], signInProviders: [] });
    const providers = { ...said, sign_in_providers: ["google", "microsoft", "Bad Name", 3, "x".repeat(65)] };
    expect(readConfig(providers).signInProviders).toEqual(["google", "microsoft"]);
    for (const bad of [null, {}, "x", { authority: 1, client_id: "a" }]) expect(readConfig(bad)).toBe(DEFAULTS);
  });

  it("names sign-in providers as people know them", () => {
    expect(["google", "microsoft", "github", "okta"].map(providerName)).toEqual(["Google", "Microsoft", "GitHub", "Okta"]);
  });
});
