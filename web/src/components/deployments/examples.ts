// The browser talks only to the developer's authenticated proxy.
const react = `import { HttpAgent } from "@ag-ui/client";
import { useState } from "react";

export function TryAgent() {
  const [reply, setReply] = useState("");
  async function ask() {
    const agent = new HttpAgent({
      url: "/api/assistant",
      threadId: crypto.randomUUID(),
      initialMessages: [
        { id: crypto.randomUUID(), role: "user", content: "Hello" }
      ]
    });
    setReply("");
    await agent.runAgent({}, {
      onTextMessageContentEvent({ event }) {
        setReply(text => text + event.delta);
      }
    });
  }
  return <><button onClick={ask}>Ask</button><p>{reply}</p></>;
}`;

export function examples(endpoint: string) {
  const python = `import os, uuid, requests

def stream(customer_id, body):
    # Get customer_id from the authenticated session.
    with requests.post(
        ${JSON.stringify(endpoint)},
        headers={
            "Authorization": "Bearer " + os.environ["LOAMZ_KEY"],
            "Loamz-User": customer_id,
            "Accept": "text/event-stream",
        },
        json=body, stream=True, timeout=(10, 1800)
    ) as response:
        response.raise_for_status()
        yield from response.iter_content(chunk_size=None)

if __name__ == "__main__":
    body = {
        "threadId": str(uuid.uuid4()),
        "runId": str(uuid.uuid4()),
        "messages": [{
            "id": str(uuid.uuid4()), "role": "user", "content": "Hello"
        }]
    }
    for chunk in stream(os.environ["LOAMZ_USER"], body):
        print(chunk.decode(), end="", flush=True)`;
  const curl = `run=$(uuidgen)
curl -N '${endpoint.replaceAll("'", "'\\''")}' \\
  -H "Authorization: Bearer $LOAMZ_KEY" \\
  -H "Loamz-User: $LOAMZ_USER" \\
  -H "Accept: text/event-stream" \\
  -H "Content-Type: application/json" \\
  --data "{
    \\"threadId\\": \\"$run\\",
    \\"runId\\": \\"$run\\",
    \\"messages\\": [{
      \\"id\\": \\"$run\\", \\"role\\": \\"user\\", \\"content\\": \\"Hello\\"
    }]
  }"`;
  return { curl, Python: python, React: react };
}
