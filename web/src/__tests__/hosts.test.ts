import { describe, expect, it } from "vitest";
import { allowedHost } from "@/src/lib/hosts";

describe("who may frame the console", () => {
  const hosts = ["https://*.data.example.com", "http://localhost:5175"];
  it("takes exact origins and one workspace name, and nothing else", () => {
    expect(allowedHost("https://w-1.data.example.com", hosts)).toBe(true);
    expect(allowedHost("http://localhost:5175", hosts)).toBe(true);
    for (const other of [
      "https://data.example.com",
      "https://a.b.data.example.com",
      "https://w-1.data.example.com.evil.test",
      "https://evil.test/.data.example.com",
      "http://w-1.data.example.com",
      "https://w-1xdata.example.com",
    ]) {
      expect(allowedHost(other, hosts)).toBe(false);
    }
    expect(allowedHost("https://w-1.data.example.com", [])).toBe(false);
  });
});
