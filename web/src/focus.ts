/** On a touch screen, a text box never takes focus by itself. Focus there opens the on-screen keyboard, which covers nearly half the screen
 * before the person has chosen to type: so `autoFocus`, a dialog moving focus to its first field, or any other `focus()` call on a text box
 * does nothing. Tapping a box still works (the browser focuses it itself, not through this call).
 *
 * The few places where the keyboard is already up and typing carries on (the box after Send, picking an @mention) ask with `focusNow`.
 */
const NOT_TEXT = new Set(["button", "checkbox", "radio", "range", "color", "file", "image", "submit", "reset", "hidden"]);
const nativeFocus = HTMLElement.prototype.focus;

const takesText = (el: Element | null): boolean =>
  el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && !NOT_TEXT.has(el.type)) || (el instanceof HTMLElement && el.isContentEditable);

/** Gives a box focus even on a touch screen: only for when the person is already typing. */
export function focusNow(el: HTMLElement | null | undefined, options?: FocusOptions): void {
  nativeFocus.call(el, options);
}

export function keepKeyboardClosedUntilTapped(): void {
  HTMLElement.prototype.focus = function focus(this: HTMLElement, options?: FocusOptions) {
    if (window.matchMedia("(pointer: coarse)").matches && takesText(this)) return;
    nativeFocus.call(this, options);
  };
}
