import { AlertCircle } from "lucide-react";
import { Button } from "@/src/design";

export function LoadError({ message, retry }: { message: string; retry: () => void }) {
  return (
    <div
      role="alert"
      className="my-2 flex flex-wrap items-center gap-2 rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm"
    >
      <AlertCircle className="shrink-0 text-danger" />
      <span className="min-w-36 flex-1 break-words">{message}</span>
      <Button size="sm" onClick={retry}>
        Try again
      </Button>
    </div>
  );
}
