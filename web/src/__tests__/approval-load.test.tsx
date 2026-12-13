import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { ApprovalsWorkspace } from "@/src/components/approvals/ApprovalsWorkspace";

const api = vi.hoisted(() => ({ GET: vi.fn() }));
vi.mock("@/src/lib/auth", () => ({
  useAuth: () => ({ workspace: "w1" }),
  useAgentsApi: () => api,
}));

it("shows the approvals empty state only after a successful read", async () => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  const container = document.createElement("div");
  const root = createRoot(container);
  api.GET.mockResolvedValueOnce({ error: { detail: "Service unavailable" } })
    .mockRejectedValueOnce(new Error("Connection lost"))
    .mockResolvedValueOnce({ data: { items: [] } });
  await act(async () => root.render(<ApprovalsWorkspace />));
  for (const reason of ["Service unavailable", "Connection lost"]) {
    const alert = container.querySelector('[role="alert"]');
    expect(alert?.textContent).toContain(reason);
    expect(container.textContent).not.toContain("Nothing waits for you");
    const retry = alert!.querySelector("button")!;
    expect(retry.textContent).toContain("Try again");
    await act(async () => retry.click());
  }
  expect(container.querySelector('[role="alert"]')).toBeNull();
  expect(container.textContent).toContain("Nothing waits for you");
  expect(api.GET).toHaveBeenCalledTimes(3);
  await act(async () => root.unmount());
});
