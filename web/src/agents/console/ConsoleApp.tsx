import "katex/dist/katex.min.css";
import "./console.css";
import { useEffect } from "react";
import type { Me } from "../../api";
import { ConfirmHost, Toaster } from "../../design";
import { AuthProvider } from "./contexts/AuthContext";
import { ThemeProvider } from "./contexts/ThemeContext";
import Console from "./app/Console";
import { installHistory } from "./shims/next-navigation";
import { AgentsHostContext, EmbeddedContext, type AgentsHost, type Embedded } from "./contexts/ConsoleNav";

/** The original Loamz agents console, running inside the chat app: same screens, same behaviour, one sign-in and one theme. */
export default function ConsoleApp({ me, onSignOut, embedded = null, host = null }: { me: Me; onSignOut: () => void; embedded?: Embedded; host?: AgentsHost }) {
  useEffect(() => installHistory(), []);
  return (
    <ThemeProvider>
      <AuthProvider me={me} onSignOut={onSignOut}>
        <EmbeddedContext.Provider value={embedded}>
          <AgentsHostContext.Provider value={host}>
            <div className={`agents-console block h-full min-h-0 w-full${embedded ? " embedded" : ""}`}><Console /></div>
          </AgentsHostContext.Provider>
        </EmbeddedContext.Provider>
        <ConfirmHost />
        <Toaster />
      </AuthProvider>
    </ThemeProvider>
  );
}
