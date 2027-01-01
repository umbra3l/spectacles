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

/** Tauri's Android WebView user agent contains "Android"; desktop user agents do not. */
export function isAndroidUserAgent(userAgent: string | undefined): boolean {
  return /Android/i.test(userAgent ?? "");
}

export function isAndroid(): boolean {
  return typeof navigator !== "undefined" && isAndroidUserAgent(navigator.userAgent);
}

const INTERACTIVE_SELECTOR =
  "input, textarea, select, [contenteditable], button, a[href], summary";

/**
 * True when keyboard events on `target` belong to a form control, editable region or
 * activatable element rather than to global reader shortcuts. Accepts Text nodes
 * (via parentElement) and plain fake objects in unit tests.
 */
const NON_TEXT_INPUT_TYPES = new Set([
  "range",
  "checkbox",
  "radio",
  "button",
  "submit",
  "reset",
  "color",
  "file",
  "image",
]);

/**
 * True when a contextmenu on `target` should keep the native cut/copy/paste menu:
 * text-entry fields and editable regions only (settings/sync/note/markdown editor),
 * not sliders or checkboxes.
 */
export function isNativeMenuTarget(target: unknown): boolean {
  if (!target || typeof target !== "object") return false;
  const node = target as {
    closest?: (selector: string) => unknown;
    parentElement?: { closest?: (selector: string) => unknown } | null;
  };
  const scope = typeof node.closest === "function" ? node : node.parentElement;
  if (!scope || typeof scope.closest !== "function") return false;
  const closest = (selector: string) =>
    scope.closest?.(selector) as
      | { tag?: string; type?: string; contenteditable?: boolean | string }
      | null
      | undefined;
  if (closest("textarea")) return true;
  const editable = closest("[contenteditable]");
  if (editable && editable.contenteditable !== false && editable.contenteditable !== "false") {
    return true;
  }
  const input = closest("input");
  if (!input) return false;
  return !NON_TEXT_INPUT_TYPES.has((input.type ?? "text").toLowerCase());
}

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
