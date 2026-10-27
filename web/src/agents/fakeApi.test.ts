import { describe, expect, it } from "vitest";
import { FakeAgentsApi } from "./fakeApi";

describe("demo agents", () => {
  it("creates a newest thread for the chosen agent", async () => {
    const api = new FakeAgentsApi();
    const thread = await api.newThread("helper");
    expect((await api.listThreads("helper"))[0]).toEqual(thread);
    const later = await api.newThread("helper");
    expect((await api.listThreads("helper")).slice(0, 2)).toEqual([later, thread]);
    expect(await api.messages(thread.id)).toEqual([]);
    await expect(api.newThread("missing")).rejects.toThrow();
  });
  it("streams a step, words, an approval and completion; an approval can be answered once", async () => {
    const api = new FakeAgentsApi();
    const thread = await api.newThread("helper");
    const events = [];
    for await (const event of api.send(thread.id, "Hello")) events.push(event);
    expect(events[0]?.type).toBe("step");
    expect(events.filter((e) => e.type === "text").length).toBeGreaterThan(1);
    expect(events.at(-2)?.type).toBe("approval");
    expect(events.at(-1)?.type).toBe("done");
    const approval = events.find((e) => e.type === "approval");
    if (!approval || approval.type !== "approval") throw new Error("Missing approval");
    await api.answerApproval(approval.id, true);
    await expect(api.answerApproval(approval.id, false)).rejects.toThrow();
    expect((await api.messages(thread.id))[1]?.approval?.answer).toBe(true);
  });
  it("keeps only the partial reply when stopped", async () => {
    const api = new FakeAgentsApi(); const thread = await api.newThread("helper");
    for await (const event of api.send(thread.id, "Hello")) if (event.type === "text") break;
    const reply = (await api.messages(thread.id))[1];
    expect(reply?.text).toBe("Here"); expect(reply?.approval).toBeUndefined();
  });
});
