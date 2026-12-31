/**
 * True when a tap should open the book-plate sheet instead of selecting: a coarse
 * pointer (touch) or a phone-width viewport. Desktop fine-pointer windows wider
 * than 760px keep the click-select / double-click-read behaviour unchanged.
 * Evaluated at event time, so it tracks the current pointer/width without state.
 */
export function isTouchLayout(): boolean {
  if (typeof window === "undefined") return false;
  return window.matchMedia("(pointer: coarse)").matches || window.innerWidth <= 760;
}

const INTERACTIVE_SELECTOR =
  "input, textarea, select, [contenteditable], button, a[href], summary";

/**
 * True when keyboard events on `target` belong to a form control, editable region or
 * activatable element rather than to global reader shortcuts. Accepts Text nodes
 * (via parentElement) and plain fake objects in unit tests.
 */
export function isInteractiveTarget(target: unknown): boolean {
  if (!target || typeof target !== "object") return false;
  const node = target as {
    closest?: (selector: string) => unknown;
    parentElement?: { closest?: (selector: string) => unknown } | null;
  };
  if (typeof node.closest === "function") return Boolean(node.closest(INTERACTIVE_SELECTOR));
  const parent = node.parentElement;
  if (parent && typeof parent.closest === "function") {
    return Boolean(parent.closest(INTERACTIVE_SELECTOR));
  }
  return false;
}
