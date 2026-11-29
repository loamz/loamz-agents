import { requestJson } from "./_client";

/** What the agents server reports after erasing a person's data. */
export interface Erasure {
  status: "completed" | "incomplete";
  /** Services that could not finish; the erase can be run again. */
  failed: string[];
}

export const accountApi = {
  /** Deletes everything the agents server keeps about the signed-in person. Safe to run again. */
  async eraseMyAgentData(): Promise<Erasure> {
    return requestJson<Erasure>("/me/data", { method: "DELETE" });
  },
};
