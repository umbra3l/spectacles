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
