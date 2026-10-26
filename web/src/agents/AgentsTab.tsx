import { Icon } from "../Icon";

export default function AgentsTab() {
  return <section className="empty" aria-labelledby="helpers-title"><Icon name="agents" size={28} /><h1 id="helpers-title">No helpers yet</h1><p>Helpers join your chats when you ask them to.</p><button className="btn" disabled>Add a helper</button></section>;
}
