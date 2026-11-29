"use client";

import { Trash2, MessageSquare } from "lucide-react";
import { Button, Section, toast } from "../../../../design";
import { api } from "../../lib/api";
import type { Agent, ToolInfo } from "../../lib/api/agents";
import type { Group } from "../../lib/api/groups";
import { Avatar } from "../../components/groups/Avatar";
import { ContactsSection } from "../../components/ContactsSection";
import { AbilitiesField, AdvancedField, FormPage, IdentityFields, InstructionsField, useAgentForm } from "./agentForm";
import { ScheduleList } from "./ScheduleList";

/** One agent as a contact card beside its conversation: who it is, what it can do, the groups it is in and who it may message. */
export function AgentDetail({ agent, others, groups, onChat, onOpenGroup, tools, onBack, onSaved, onPictureChanged, onDelete }: { agent: Agent; others: Agent[]; groups: Group[]; onChat: () => void; onOpenGroup: (groupId: string) => void; tools: ToolInfo[]; onBack: () => void; onSaved: (a: Agent) => void; onPictureChanged: () => void; onDelete: () => void }) {
  const form = useAgentForm(agent);
  const save = async () => {
    const saved = await form.save();
    if (!saved) return;
    toast.success("Saved");
    onSaved(saved);
    onPictureChanged();
  };

  return (
    <FormPage
      title={agent.name}
      subtitle={agent.role || "No job set yet"}
      onBack={onBack}
      actions={
        <>
          {form.dirty && <Button onClick={() => { form.setValue(form.initial); form.setPhoto(null); }}>Discard</Button>}
          <Button variant="primary" disabled={!form.ready || !form.dirty || form.busy} onClick={() => void save()}>{form.busy ? "Saving…" : "Save changes"}</Button>
        </>
      }
    >
      <div className="space-y-6">
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button variant="primary" onClick={onChat}><MessageSquare /> Chat with {agent.name}</Button>
          <Button variant="ghost" onClick={onDelete} className="text-danger"><Trash2 /> Delete</Button>
        </div>
        <div className="grid items-start gap-6 @4xl:grid-cols-2">
          <div className="space-y-6">
            <IdentityFields form={form} />
            <InstructionsField form={form} />
            {groups.length > 0 && (
              <Section filled title="Groups" description={`${agent.name} sees what is said in these.`}>
                <ul className="space-y-1">
                  {groups.map((g) => (
                    <li key={g.id}>
                      <Button variant="ghost" onClick={() => onOpenGroup(g.id)} className="h-auto! w-full justify-start gap-3 px-2 py-2 text-left font-normal">
                        <Avatar name={g.name} src={g.avatar} className="size-10" />
                        <span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground">{g.name}</span>
                        <span className="shrink-0 text-xs text-muted">{g.members.length} members</span>
                      </Button>
                    </li>
                  ))}
                </ul>
              </Section>
            )}
            <ContactsSection agent={agent} others={others} />
          </div>
          <div className="space-y-6">
            <Section filled title="Schedules" description={`What ${agent.name} does on its own at set times, and reports in its chat. Anything that changes something still asks you first.`}>
              <ScheduleList agentId={agent.id} agentName={agent.name} />
            </Section>
            <AbilitiesField form={form} tools={tools} />
            <AdvancedField form={form} />
          </div>
        </div>
      </div>
    </FormPage>
  );
}
