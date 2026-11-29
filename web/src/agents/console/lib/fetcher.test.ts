import { describe, expect, it } from "vitest";
import { inWorkspace, setWorkspace } from "./fetcher";

describe("a framed console keeps to its workspace", () => {
  it("lists, creates and asks within it, and does nothing without one", () => {
    expect(inWorkspace("/agents-api/api/v1/threads")[0]).toBe("/agents-api/api/v1/threads");
    setWorkspace("w1");
    expect(inWorkspace("/agents-api/api/v1/threads?page_size=5")[0]).toBe("/agents-api/api/v1/threads?page_size=5&data_workspace=w1");
    expect(JSON.parse(String(inWorkspace("/agents-api/api/v1/threads", { method: "POST", body: "{}" })[1].body))).toEqual({ data_workspace: "w1" });
    expect(JSON.parse(String(inWorkspace("/agents-api/api/v1/chat", { method: "POST", body: '{"prompt":"hi"}' })[1].body))).toEqual({ data: { workspace: "w1" }, prompt: "hi" });
    expect(inWorkspace("/agents-api/api/v1/threads/t/messages")[0]).toBe("/agents-api/api/v1/threads/t/messages");
    setWorkspace(null);
  });
});
