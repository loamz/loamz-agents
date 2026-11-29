import { requestJson } from "./_client";

/** What the account remembers about how the user wants things (see `lib/preferences-sync.ts`). */
export interface Preferences {
  custom_instructions: string;
  timezone: string;
  /** What to call the user; empty means the name on their account. */
  display_name: string;
  models: Record<string, string>;
  /** Every agent of this person is switched off (no schedules, helpers or replies). Changed only by `setAgentsPaused`. */
  agents_paused?: boolean;
}

export const preferencesApi = {
  async getPreferences(): Promise<Preferences> {
    return requestJson<Preferences>("/me/preferences");
  },

  async setAgentsPaused(paused: boolean): Promise<Preferences> {
    return requestJson<Preferences>("/me/preferences/agents-paused", { method: "PUT", body: JSON.stringify({ paused }) });
  },

  async putPreferences(preferences: Preferences): Promise<Preferences> {
    return requestJson<Preferences>("/me/preferences", { method: "PUT", body: JSON.stringify(preferences) });
  },
};
