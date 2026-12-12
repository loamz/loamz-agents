import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import { takeReturnPath } from "@/src/lib/oidc";

const started = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("@/src/lib/theme", () => ({ startTheme: () => () => {} }));
vi.mock("@/src/lib/oidc", async (actual) => ({
  ...(await actual<typeof import("@/src/lib/oidc")>()),
  finishSignIn: async () => null,
  signedInBefore: () => true,
  beginSignIn: started,
}));

import { AuthProvider } from "@/src/lib/auth";

describe("a reload", () => {
  it("asks Keycloak for a new token without showing anything to click", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const screen = createRoot(document.createElement("div"));
    await act(async () => screen.render(<AuthProvider>{null}</AuthProvider>));
    expect(started).toHaveBeenCalledWith("", "", "", true);
    await act(async () => screen.unmount());
  });

  it("comes back to the page it was on, and only to a page of this site", () => {
    const back = (saved: string) => {
      sessionStorage.setItem("chat.return", saved);
      return takeReturnPath();
    };
    expect(back("/chat/?thread=t1")).toBe("/chat/?thread=t1");
    expect(back("//elsewhere.example")).toBe("/chat/");
    expect(back("https://elsewhere.example")).toBe("/chat/");
    expect(takeReturnPath()).toBe("/chat/");
  });
});
