export type Agent = { id: string; name: string; description: string; activity: string; operator: string; access: string; provider: string };
export type Thread = { id: string; agentId: string; title: string; updated: number };
export type Approval = { id: string; title: string; detail: string; answer?: boolean };
export type Message = { id: string; role: "you" | "agent"; text: string; step?: string; approval?: Approval };
export type StreamEvent = { type: "text"; delta: string } | { type: "step"; label: string } | ({ type: "approval" } & Approval) | { type: "done" };

export interface AgentsApi {
  listAgents(): Promise<Agent[]>;
  listThreads(agentId: string): Promise<Thread[]>;
  newThread(agentId: string): Promise<Thread>;
  messages(threadId: string): Promise<Message[]>;
  send(threadId: string, text: string): AsyncIterable<StreamEvent>;
  answerApproval(id: string, yes: boolean): Promise<void>;
  removeAgent(id: string): Promise<void>;
}
