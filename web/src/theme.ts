/** Light, dark, or whatever the device uses. The choice is remembered on this device; the shared design tokens switch on the `dark` class. */
export type ThemePreference = "system" | "light" | "dark";

const KEY = "chat.theme";
const query = () => window.matchMedia("(prefers-color-scheme: dark)");

export function themePreference(): ThemePreference {
  try { const v = localStorage.getItem(KEY); if (v === "light" || v === "dark") return v; } catch { /* the device default applies */ }
  return "system";
}

export function applyTheme(): void {
  const pref = themePreference();
  const dark = pref === "dark" || (pref === "system" && query().matches);
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.style.colorScheme = dark ? "dark" : "light";
  const metas = document.querySelectorAll('meta[name="theme-color"]');
  metas.forEach((m) => m.setAttribute("content", dark ? "#000000" : "#ffffff"));
}

/** What is showing now: the choice, or the device's setting when the choice is "System". */
export function effectiveTheme(): "light" | "dark" {
  const pref = themePreference();
  return pref === "system" ? (query().matches ? "dark" : "light") : pref;
}

export function setThemePreference(pref: ThemePreference): void {
  try { if (pref === "system") localStorage.removeItem(KEY); else localStorage.setItem(KEY, pref); } catch { /* applies until the page is closed */ }
  applyTheme();
  window.dispatchEvent(new Event("chat-theme"));
}

/** Applies the theme now and whenever the device's own setting changes. */
export function startTheme(): void {
  applyTheme();
  query().addEventListener("change", applyTheme);
}
