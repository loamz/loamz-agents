import { requestJson, requestList } from "./_client";

export type NoteKind = "instruction" | "decision" | "fact" | "task" | "date" | "file" | "person";
export type NoteStatus = "active" | "done" | "superseded" | "retired" | "dismissed";

/** One important point of a conversation, kept apart from its messages. Notes are a permanent record: they are replaced or retired,
 * never deleted or edited, and every time on them is the server's. `source` are the numbers of the messages it came from. */
export interface Note {
  id: string;
  kind: NoteKind;
  text: string;
  status: NoteStatus;
  pinned: boolean;
  source: number[];
  /** `stated`: the person said it. `inferred`: the agent or the writer concluded it. */
  basis: "stated" | "inferred";
  written_by: "writer" | "agent" | "person";
  effective_at: string;
  /** The person's time zone when it was recorded (IANA name): the day shown is the day they were in. */
  zone: string;
  ended_at: string | null;
  ended_reason: string | null;
  supersedes_id: string | null;
  replaced_by: string | null;
}

export interface SearchHit {
  number: number;
  at: string;
  who: "person" | "agent" | "tool";
  snippet: string;
}

/** What the agent holds in place of the older messages. */
export interface Summary {
  covers: number;
  total: number;
  text: string;
  at: string;
  rebuilt_from_originals: boolean;
}

export const notesApi = {
  /** The latest summary, or null while the agent still has every message in front of it. */
  async getSummary(threadId: string): Promise<Summary | null> {
    return requestJson<Summary | null>(`/threads/${threadId}/summary`);
  },

  /** The notes in force; with `history`, every note ever recorded (replaced and retired ones too, with when and why). */
  async getNotes(threadId: string, history = false): Promise<Note[]> {
    return requestList<Note>(`/threads/${threadId}/notes${history ? "?history=true" : ""}`);
  },

  async addNote(threadId: string, kind: NoteKind, text: string): Promise<Note> {
    return requestJson<Note>(`/threads/${threadId}/notes`, { method: "POST", body: JSON.stringify({ kind, text }) });
  },

  /** New `text` records a new note that replaces this one. `done`, `retired` and `dismissed` (never written again) are recorded steps, and
   * `active` takes a finished or retired note back. Nothing is deleted. */
  async changeNote(id: string, patch: { text?: string; status?: "active" | "done" | "retired" | "dismissed"; pinned?: boolean; reason?: string }): Promise<Note> {
    return requestJson<Note>(`/notes/${id}`, { method: "PATCH", body: JSON.stringify(patch) });
  },

  /** Everything said in the conversation, the originals and not the summary: newest matches first. */
  async searchThread(threadId: string, q: string, opts: { from?: string; to?: string; who?: string } = {}): Promise<{ items: SearchHit[]; total: number }> {
    const params = new URLSearchParams({ q });
    if (opts.from) params.set("from", opts.from);
    if (opts.to) params.set("to", opts.to);
    if (opts.who) params.set("who", opts.who);
    return requestJson<{ items: SearchHit[]; total: number }>(`/threads/${threadId}/search?${params}`);
  },
};
