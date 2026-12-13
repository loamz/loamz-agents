import { act, useCallback, useState } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it } from "vitest";
import { useWorkspaceLoad } from "@/src/lib/useWorkspaceLoad";

function Workspace({ fetchName }: { fetchName: () => Promise<string> }) {
  const [name, setName] = useState("");
  const read = useCallback(
    async (isCurrent: () => boolean) => {
      const result = await fetchName();
      if (isCurrent()) setName(result);
    },
    [fetchName],
  );
  const { loading, reload, error } = useWorkspaceLoad(true, read);
  return (
    <button aria-busy={loading} onClick={() => void reload()}>
      {error || name}
    </button>
  );
}

function pendingName() {
  let resolve!: (name: string) => void;
  const response = new Promise<string>((done) => {
    resolve = done;
  });
  return { resolve, response };
}

describe("Workspace data", () => {
  it("ignores an earlier selection that finishes after the new one", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const container = document.createElement("div");
    const root = createRoot(container);
    const first = pendingName();
    await act(async () => root.render(<Workspace fetchName={() => first.response} />));
    await act(async () => root.render(<Workspace fetchName={async () => "Buying"} />));
    expect(container.textContent).toBe("Buying");
    await act(async () => first.resolve("Accounts"));
    expect(container.textContent).toBe("Buying");
    await act(async () => root.unmount());
  });
  it("keeps the current value visible until a refresh finishes", async () => {
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const container = document.createElement("div");
    const root = createRoot(container);
    const update = pendingName();
    let initial = true;
    const fetchName = async () => {
      if (!initial) return update.response;
      initial = false;
      return "Draft";
    };
    await act(async () => root.render(<Workspace fetchName={fetchName} />));
    const button = container.querySelector("button")!;
    expect(button.getAttribute("aria-busy")).toBe("false");
    await act(async () => button.click());
    expect(button.getAttribute("aria-busy")).toBe("true");
    expect(button.textContent).toBe("Draft");
    await act(async () => update.resolve("Saved"));
    expect(button.getAttribute("aria-busy")).toBe("false");
    expect(button.textContent).toBe("Saved");
    await act(async () => root.unmount());
  });
});

it("keeps the latest retry when the original request fails afterwards", async () => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  const container = document.createElement("div");
  const root = createRoot(container);
  let rejectFirst!: (reason: Error) => void;
  const initial = new Promise<string>((_, reject) => {
    rejectFirst = reject;
  });
  let calls = 0;
  const fetchName = () => (++calls === 1 ? initial : Promise.resolve("Latest"));
  await act(async () => root.render(<Workspace fetchName={fetchName} />));
  await act(async () => container.querySelector("button")!.click());
  expect(container.textContent).toBe("Latest");
  await act(async () => rejectFirst(new Error("Outdated")));
  expect(container.textContent).toBe("Latest");
  await act(async () => root.unmount());
});
