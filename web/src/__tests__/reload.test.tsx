import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import { takeReturnPath } from "@/src/lib/oidc";

const started = vi.hoisted(() => vi.fn(async () => {}));
vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
vi.mock("@/src/lib/theme", () => ({ startTheme: () => () => {}, effectiveTheme: () => "light" }));
vi.mock("@/src/lib/oidc", async (actual) => ({
  ...(await actual<typeof import("@/src/lib/oidc")>()),
  finishSignIn: async () => null,
  beginSignIn: started,
}));

import { ConsoleShell } from "@/src/components/ConsoleShell";
import { AuthProvider } from "@/src/lib/auth";

describe("a visit without a token", () => {
  it("opens the sign-in page without showing anything to click", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const container = document.createElement("div");
    const screen = createRoot(container);
    await act(async () => screen.render(<AuthProvider><ConsoleShell>{null}</ConsoleShell></AuthProvider>));
    expect(started).toHaveBeenCalledOnce();
    expect(container.querySelector("button")).toBeNull();
    await act(async () => screen.unmount());
  });

  it("says why and offers to try again when the sign-in page cannot be opened", async () => {
    started.mockRejectedValueOnce(new Error("No connection"));
    const container = document.createElement("div");
    const screen = createRoot(container);
    await act(async () => screen.render(<AuthProvider><ConsoleShell>{null}</ConsoleShell></AuthProvider>));
    expect(container.querySelector('[role="alert"]')?.textContent).toBe("No connection");
    started.mockClear();
    await act(async () => container.querySelector("button")!.click());
    expect(started).toHaveBeenCalledOnce();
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
