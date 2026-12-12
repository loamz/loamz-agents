import { useEffect, useRef, useState } from "react";
import { Markdown } from "@/src/components/Markdown";

/** How often more of the answer is shown. */
const STEP_MS = 30;

/** The server sends an answer in batches. Each step shows a part of what is waiting: quickly when much is, never stalling. */
export function revealed(shown: number, total: number): number {
  return Math.min(total, shown + Math.max(2, Math.ceil((total - shown) / 8)));
}

/** The answer as it arrives, written out steadily instead of a batch at a time. */
export function StreamedText({ text }: { text: string }) {
  const [shown, setShown] = useState(0);
  const end = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (shown >= text.length) return;
    const next = setTimeout(() => setShown((n) => revealed(n, text.length)), STEP_MS);
    return () => clearTimeout(next);
  }, [shown, text]);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "nearest" });
  }, [shown]);

  return (
    <>
      <Markdown text={text.slice(0, shown)} />
      <div ref={end} />
    </>
  );
}
