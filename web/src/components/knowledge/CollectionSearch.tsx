import { useState } from "react";
import { Search } from "lucide-react";
import { Button, Input, Section, toast } from "@/src/design";
import { formatProblem, type PassageView } from "@/src/lib/api";
import { useAgentsApi, useAuth } from "@/src/lib/auth";

export function useCollectionSearch(collectionId: string) {
  const { workspace } = useAuth();
  const api = useAgentsApi();
  const [question, setQuestion] = useState("");
  const [searching, setSearching] = useState(false);
  const [passages, setPassages] = useState<PassageView[] | null>(null);

  const handleSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!api || !question.trim()) return;
    setSearching(true);
    try {
      const res = await api.POST("/api/v1/workspaces/{ws}/collections/{id}/search", {
        params: { path: { ws: workspace, id: collectionId } },
        body: { question: question.trim(), limit: 5 },
      });
      if (res.error) {
        toast.error(formatProblem(res.error, "Search failed"));
        return;
      }
      setPassages(res.data ?? []);
    } finally {
      setSearching(false);
    }
  };

  return { question, setQuestion, searching, passages, handleSearch };
}

export function CollectionSearch({ search }: { search: ReturnType<typeof useCollectionSearch> }) {
  const { question, setQuestion, searching, passages, handleSearch } = search;
  return (
    <Section title="Test search" description="Ask a question to test retrieval against this collection.">
      <div className="flex flex-col gap-3">
        <form onSubmit={handleSearch} className="flex items-center gap-2">
          <Input
            value={question}
            onChange={(e) => setQuestion(e.target.value)}
            placeholder="Ask a question to test retrieval…"
            className="flex-1"
          />
          <Button type="submit" variant="primary" disabled={searching || !question.trim()}>
            <Search />
            <span>{searching ? "Searching…" : "Search"}</span>
          </Button>
        </form>
        {passages && (
          <div className="flex flex-col gap-2">
            {passages.length === 0 ? (
              <p className="text-xs text-muted">No matching passages found.</p>
            ) : (
              passages.map((passage, index) => (
                <article
                  key={`${passage.source}-${index}`}
                  className="rounded-lg border border-border bg-card p-3 text-xs"
                >
                  <div className="mb-1 flex items-center justify-between text-2xs text-muted">
                    <span className="font-mono">{passage.source}</span>
                    <span>score {passage.score.toFixed(3)}</span>
                  </div>
                  <p className="whitespace-pre-wrap text-foreground">{passage.text}</p>
                </article>
              ))
            )}
          </div>
        )}
      </div>
    </Section>
  );
}
