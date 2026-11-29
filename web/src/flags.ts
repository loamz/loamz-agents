export function getFlag(name: string): boolean {
  try { return localStorage.getItem(`chat.flag.${name}`) === "1"; } catch { return false; }
}

export function setFlag(name: string, value: boolean): void {
  try { localStorage.setItem(`chat.flag.${name}`, value ? "1" : "0"); } catch { /* Keep the choice for this session. */ }
}

/** Whether Enter sends a message: the person's own choice if they made one, otherwise yes where there is a mouse (a computer) and no on a
 * touch phone, where Enter adds a line and the Send button sends. Shift+Enter always adds a line. */
export function enterSends(): boolean {
  try {
    const chosen = localStorage.getItem("chat.flag.enter-sends");
    if (chosen === "1") return true;
    if (chosen === "0") return false;
  } catch { /* the default for this device */ }
  return window.matchMedia("(pointer: fine)").matches;
}

export const setEnterSends = (value: boolean): void => setFlag("enter-sends", value);
