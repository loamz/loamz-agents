import { AlertCircle } from "lucide-react";
import { Button } from "@/src/design";

export function LoadError({ message, retry }: { message: string; retry: () => void }) {
  return (
    <div
      role="alert"
      className="my-2 flex min-w-0 flex-wrap items-center gap-2 rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm"
    >
      <div className="flex min-w-0 flex-[1_1_10rem] items-center gap-2">
        <AlertCircle className="shrink-0 text-danger" />
        <span className="min-w-0 [overflow-wrap:anywhere]">{message}</span>
      </div>
      <Button size="sm" onClick={retry}>
        Try again
      </Button>
    </div>
  );
}
