export type ThemePreference = "system" | "light" | "dark";

const KEY = "chat.theme";
const query = () => window.matchMedia("(prefers-color-scheme: dark)");

/** What the person chose; `system` follows the device. */
export function themePreference(): ThemePreference {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark") return v;
  } catch {
    /* device default applies */
  }
  return "system";
}

export function showTheme(dark: boolean): void {
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.style.colorScheme = dark ? "dark" : "light";
}

export function applyTheme(): void {
  if (typeof window === "undefined") return;
  showTheme(effectiveTheme() === "dark");
}

export function effectiveTheme(): "light" | "dark" {
  if (typeof window === "undefined") return "light";
  const pref = themePreference();
  return pref === "system" ? (query().matches ? "dark" : "light") : pref;
}

export function setThemePreference(pref: ThemePreference): void {
  try {
    if (pref === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, pref);
  } catch {
    /* session only */
  }
  applyTheme();
  window.dispatchEvent(new Event("chat-theme"));
}

export function startTheme(): () => void {
  if (typeof window === "undefined") return () => {};
  applyTheme();
  const q = query();
  q.addEventListener("change", applyTheme);
  return () => q.removeEventListener("change", applyTheme);
}
