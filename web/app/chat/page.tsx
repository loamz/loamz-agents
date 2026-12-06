import { Suspense } from "react";
import { ChatWorkspace } from "@/src/components/chat/ChatWorkspace";

export default function ChatPage() {
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          Loading chat…
        </div>
      }
    >
      <ChatWorkspace />
    </Suspense>
  );
}
