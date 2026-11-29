import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { effectiveTheme, setThemePreference, themePreference, type ThemePreference } from "../../../theme";

/** The console's theme hook, backed by the chat app's own theme (one choice for the whole app). */
type Theme = "light" | "dark";
export type { ThemePreference };
type ThemeContextType = { theme: Theme; preference: ThemePreference; setPreference: (preference: ThemePreference) => void; toggleTheme: () => void };
const ThemeContext = createContext<ThemeContextType | undefined>(undefined);

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [, tick] = useState(0);
  useEffect(() => { const on = () => tick((n) => n + 1); window.addEventListener("chat-theme", on); return () => window.removeEventListener("chat-theme", on); }, []);
  const theme = effectiveTheme();
  const toggleTheme = useCallback(() => setThemePreference(theme === "dark" ? "light" : "dark"), [theme]);
  return <ThemeContext.Provider value={{ theme, preference: themePreference(), setPreference: setThemePreference, toggleTheme }}>{children}</ThemeContext.Provider>;
}

export function useTheme() {
  const context = useContext(ThemeContext);
  if (!context) throw new Error("useTheme must be used within a ThemeProvider");
  return context;
}
