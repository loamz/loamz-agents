import "katex/dist/katex.min.css";
import "./console.css";
import { useEffect } from "react";
import type { Me } from "../../api";
import { ConfirmHost, Toaster } from "../../design";
import { AuthProvider } from "./contexts/AuthContext";
import { ThemeProvider } from "./contexts/ThemeContext";
import Console from "./app/Console";
import { installHistory } from "./shims/next-navigation";

/** The original Loamz agents console, running inside the chat app: same screens, same behaviour, one sign-in and one theme. */
export default function ConsoleApp({ me, onSignOut }: { me: Me; onSignOut: () => void }) {
  useEffect(() => installHistory(), []);
  return (
    <ThemeProvider>
      <AuthProvider me={me} onSignOut={onSignOut}>
        <div className="agents-console block h-full min-h-0 w-full"><Console /></div>
        <ConfirmHost />
        <Toaster />
      </AuthProvider>
    </ThemeProvider>
  );
}
