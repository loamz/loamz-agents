import { useState } from "react";
import { Segmented } from "@/src/design";
import { CopyValue } from "./CopyValue";
import { examples } from "./examples";

const failures = {
  interrupt_open: "Answer all pending approvals before sending a new message.",
  already_decided: "This approval already received a different answer.",
  unknown_interrupt: "Check the customer, conversation and approval ID.",
  forbidden: "Check that the key and deployment are active.",
  timeout: "Rejoin with the same thread ID and no new message.",
  failed: "The agent could not answer. Check server logs.",
};
const advice = {
  curl: "Run on your server with LOAMZ_KEY and LOAMZ_USER set. Each invocation starts a new conversation.",
  Python: "Install requests. Set LOAMZ_KEY and LOAMZ_USER on your server for the sample request.",
  React:
    "Install @ag-ui/client. Implement /api/assistant on your server with the Python stream function. Forward the body and return text/event-stream.",
};

export function IntegrationExamples({ endpoint }: { endpoint: string }) {
  const [language, setLanguage] = useState<keyof typeof advice>("curl");
  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <h3 className="text-sm font-semibold">Connect your app</h3>
        <CopyValue value={endpoint} label="endpoint" />
        <p className="text-xs leading-relaxed text-muted">
          Your server sets Authorization with the bearer key and Loamz-User from the signed-in customer. Keep
          both out of browser requests to Loamz.
        </p>
      </div>
      <div className="space-y-2">
        <Segmented
          label="Language"
          options={Object.keys(advice).map((value) => ({ label: value, value }))}
          value={language}
          onChange={(v) => setLanguage(v as keyof typeof advice)}
        />
        <p className="text-xs text-muted">{advice[language]}</p>
        <CopyValue value={examples(endpoint)[language]} label={language + " example"} />
      </div>
      <details className="text-xs leading-relaxed">
        <summary className="cursor-pointer font-medium">Handle approvals and stream errors</summary>
        <p className="my-2">
          When RUN_FINISHED has an interrupt outcome, show each interrupt’s metadata.tool and
          metadata.arguments. On the same thread, include every decision in a new run’s resume array.
        </p>
        <CopyValue
          label="resume example"
          value={JSON.stringify(
            { resume: [{ interruptId: "approval-id", status: "resolved", payload: { approve: false } }] },
            null,
            2,
          )}
        />
        <h4 className="mt-3 font-semibold">RUN_ERROR codes</h4>
        <dl>
          {Object.entries(failures).map(([code, hint]) => (
            <div key={code} className="mt-2">
              <dt className="font-mono">{code}</dt>
              <dd className="text-muted">{hint}</dd>
            </div>
          ))}
        </dl>
      </details>
    </div>
  );
}
