export interface Bookmark {
  id: string;
  hash: string;
  locator: string;
  label: string;
  createdAt: number;
  updatedAt: number;
}

export interface BookmarkPosition {
  kind: "page" | "cfi" | "scroll";
  page: number | null;
  total: number | null;
  cfi: string | null;
  /** EPUB fraction or scroll ratio, 0..1. */
  fraction: number | null;
}

const FRACTION_TOLERANCE = 0.01;

function clamp01(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  return Math.min(1, Math.max(0, value));
}

function positiveInt(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 1) return null;
  return Math.round(value);
}

/** Parse a stored progress/bookmark locator; unknown shapes yield null. */
export function parseBookmarkPosition(locator: string): BookmarkPosition | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(locator);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object") return null;
  const data = parsed as Record<string, unknown>;
  if (data.kind === "page") {
    const page = positiveInt(data.page);
    if (page === null) return null;
    return { kind: "page", page, total: positiveInt(data.total), cfi: null, fraction: null };
  }
  if (data.kind === "cfi") {
    const cfi = typeof data.cfi === "string" && data.cfi.length > 0 ? data.cfi : null;
    const fraction = clamp01(data.fraction);
    if (cfi === null && fraction === null) return null;
    return { kind: "cfi", page: null, total: null, cfi, fraction };
  }
  if (data.kind === "scroll") {
    const fraction = clamp01(data.ratio);
    if (fraction === null) return null;
    return { kind: "scroll", page: null, total: null, cfi: null, fraction };
  }
  return null;
}

function percentOf(position: BookmarkPosition): number | null {
  if (position.kind === "page") {
    if (position.page === null || !position.total) return null;
    return Math.min(1, position.page / position.total);
  }
  return position.fraction;
}

/** Reading progress implied by a locator, 0..1 (0 when it cannot be derived). */
export function bookmarkPercent(locator: string): number {
  const position = parseBookmarkPosition(locator);
  return position ? (percentOf(position) ?? 0) : 0;
}

/** Short default label for a newly added bookmark. */
export function bookmarkLabel(locator: string): string {
  const position = parseBookmarkPosition(locator);
  if (!position) return "Bookmark";
  if (position.kind === "page" && position.page !== null) return `Page ${position.page}`;
  return `${Math.round(bookmarkPercent(locator) * 100)}%`;
}

/**
 * Loose "is this position already bookmarked?" check: same page for paged
 * locators, same CFI or fraction within 1% for EPUB, same ratio within 1% for
 * scrolled text, and a fraction comparison when the reading mode changed.
 */
export function bookmarkMatches(bookmarkLocator: string, currentLocator: string): boolean {
  const a = parseBookmarkPosition(bookmarkLocator);
  const b = parseBookmarkPosition(currentLocator);
  if (!a || !b) return false;
  if (a.kind === "page" && b.kind === "page") return a.page === b.page;
  if (a.kind === "cfi" && b.kind === "cfi") {
    if (a.cfi && b.cfi && a.cfi === b.cfi) return true;
    if (a.fraction === null || b.fraction === null) return false;
    return Math.abs(a.fraction - b.fraction) <= FRACTION_TOLERANCE;
  }
  if (a.kind === "scroll" && b.kind === "scroll") {
    if (a.fraction === null || b.fraction === null) return false;
    return Math.abs(a.fraction - b.fraction) <= FRACTION_TOLERANCE;
  }
  const pa = percentOf(a);
  const pb = percentOf(b);
  return pa !== null && pb !== null && Math.abs(pa - pb) <= FRACTION_TOLERANCE;
}
