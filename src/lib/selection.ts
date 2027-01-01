import type { LibraryBook } from "./library";

type HashOnly = Pick<LibraryBook, "hash">;

/** Add or remove one hash, returning a new array. */
export function toggleHashed(selected: string[], hash: string): string[] {
  return selected.includes(hash)
    ? selected.filter((entry) => entry !== hash)
    : [...selected, hash];
}

/** Drop selected hashes that no longer exist in the library. */
export function pruneHashes(selected: string[], books: HashOnly[]): string[] {
  const existing = new Set(books.map((book) => book.hash));
  return selected.filter((hash) => existing.has(hash));
}

/** Selected books that are on disk; a missing `downloaded` flag counts as local. */
export function shareableHashes(
  books: Pick<LibraryBook, "hash" | "downloaded">[],
  selected: string[],
): string[] {
  const chosen = new Set(selected);
  return books
    .filter((book) => chosen.has(book.hash) && book.downloaded !== false)
    .map((book) => book.hash);
}

/** True when every visible book is selected; an empty view is never "all selected". */
export function allSelected(visible: HashOnly[], selected: string[]): boolean {
  if (visible.length === 0) return false;
  const chosen = new Set(selected);
  return visible.every((book) => chosen.has(book.hash));
}

/** Select every visible book, or clear the visible ones if all are already selected. */
export function toggleAllHashes(selected: string[], visible: HashOnly[]): string[] {
  if (allSelected(visible, selected)) {
    const visibleHashes = new Set(visible.map((book) => book.hash));
    return selected.filter((hash) => !visibleHashes.has(hash));
  }
  const next = [...selected];
  for (const book of visible) {
    if (!next.includes(book.hash)) next.push(book.hash);
  }
  return next;
}
