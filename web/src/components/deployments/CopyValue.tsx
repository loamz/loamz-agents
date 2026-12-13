import { Copy } from "lucide-react";
import { Button, toast } from "@/src/design";

export function CopyValue({ value, label }: { value: string; label: string }) {
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      toast.success("Copied");
    } catch {
      toast.error("Select the text to copy it manually.");
    }
  };
  return (
    <div className="flex min-w-0 items-start gap-2 rounded-lg border border-border bg-card px-3 py-2">
      <pre className="min-w-0 flex-1 select-all whitespace-pre-wrap break-all font-mono text-xs leading-relaxed">
        {value}
      </pre>
      <Button size="icon-sm" variant="ghost" aria-label={"Copy " + label} onClick={copy}>
        <Copy />
      </Button>
    </div>
  );
}
