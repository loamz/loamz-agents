"use client";

import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { cn } from "@/src/design";

/**
 * Renders Markdown (GFM tables, task lists, strikethrough, code blocks) safely without raw HTML.
 *
 * Images are never loaded: the text is a model's, which a document it read can steer, and a browser fetching an image address
 * would send whatever was written into it. An image is shown as a link the person may choose to follow, with its address in view.
 */
export function Markdown({ text, className }: { text: string; className?: string }) {
  return (
    <div className={cn("space-y-2 text-sm leading-relaxed break-words", className)}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          h1: ({ children }) => <h1 className="mt-3 text-base font-semibold text-foreground">{children}</h1>,
          h2: ({ children }) => <h2 className="mt-3 text-sm font-semibold text-foreground">{children}</h2>,
          h3: ({ children }) => <h3 className="mt-2 text-xs font-semibold uppercase tracking-wide text-muted">{children}</h3>,
          p: ({ children }) => <p className="leading-relaxed">{children}</p>,
          ul: ({ children }) => <ul className="list-disc space-y-1 pl-5">{children}</ul>,
          ol: ({ children }) => <ol className="list-decimal space-y-1 pl-5">{children}</ol>,
          li: ({ children }) => <li>{children}</li>,
          img: ({ src, alt }) => {
            const address = typeof src === "string" ? src : "";
            return (
              <a href={address || undefined} target="_blank" rel="noopener noreferrer" className="break-all text-accent underline underline-offset-2">
                {alt ? `${alt}: ` : "Image: "}
                {address}
              </a>
            );
          },
          a: ({ href, children }) => (
            <a
              href={href}
              target="_blank"
              rel="noopener noreferrer"
              className="text-accent underline underline-offset-2 hover:text-accent-hover"
            >
              {children}
            </a>
          ),
          blockquote: ({ children }) => (
            <blockquote className="border-l-2 border-border pl-3 text-muted italic">
              {children}
            </blockquote>
          ),
          code: ({ className: codeClass, children }) => {
            const isBlock = Boolean(codeClass && codeClass.startsWith("language-"));
            if (isBlock) {
              return (
                <code className={cn("block font-mono text-xs text-code-foreground", codeClass)}>
                  {children}
                </code>
              );
            }
            return (
              <code className="rounded bg-surface-alt px-1 py-0.5 font-mono text-xs text-foreground">
                {children}
              </code>
            );
          },
          pre: ({ children }) => (
            <pre className="my-2 max-h-96 overflow-auto rounded-lg bg-code p-3 font-mono text-xs text-code-foreground">
              {children}
            </pre>
          ),
          table: ({ children }) => (
            <div className="my-2 overflow-x-auto rounded-lg border border-border">
              <table className="w-full border-collapse text-left text-xs">{children}</table>
            </div>
          ),
          thead: ({ children }) => <thead className="bg-surface-alt text-muted">{children}</thead>,
          th: ({ children }) => <th className="border-b border-border px-3 py-1.5 font-medium">{children}</th>,
          td: ({ children }) => <td className="border-b border-border/60 px-3 py-1.5">{children}</td>,
          hr: () => <hr className="my-3 border-border" />,
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
