import { titleFromPath, type BookFormat } from "./format";

export interface LibraryBook {
  hash: string;
  path: string;
  format: BookFormat;
  size: number;
  addedAt: number;
  /** False for catalog-only rows pulled from sync; missing on older rows = local. */
  downloaded?: boolean;
}

/** A synced book that is listed but not yet fetched for offline reading. */
export function isCloudOnly(book: Pick<LibraryBook, "downloaded">): boolean {
  return book.downloaded === false;
}

export type SortMode = "newest" | "title" | "size";
export type FormatFilter = BookFormat | "all";

export interface ReadingProgress {
  percent: number;
  updatedAt: number;
}

/**
 * At/above this fraction a book counts as finished and leaves "Continue reading".
 * EPUB fractions rarely land on exactly 1 and the last page of a short book
 * should not keep nagging, so leave a little headroom below 100%.
 */
export const FINISHED_THRESHOLD = 0.99;

/** Started but unfinished books, most recently read first. Does not mutate inputs. */
export function sortContinueReading(
  books: LibraryBook[],
  progress: Record<string, ReadingProgress>,
): LibraryBook[] {
  return books
    .filter((book) => {
      const entry = progress[book.hash];
      return entry !== undefined && entry.percent > 0.005 && entry.percent < FINISHED_THRESHOLD;
    })
    .sort((a, b) => {
      const ea = progress[a.hash];
      const eb = progress[b.hash];
      return (
        eb.updatedAt - ea.updatedAt ||
        eb.percent - ea.percent ||
        a.hash.localeCompare(b.hash)
      );
    });
}

export function formatCounts(books: LibraryBook[]): Record<BookFormat, number> {
  const counts: Record<BookFormat, number> = { epub: 0, pdf: 0, markdown: 0, txt: 0 };
  for (const book of books) {
    counts[book.format] += 1;
  }
  return counts;
}

export function filterBooks(
  books: LibraryBook[],
  query: string,
  format: FormatFilter,
): LibraryBook[] {
  const needle = query.trim().toLowerCase();
  return books.filter((book) => {
    if (format !== "all" && book.format !== format) return false;
    if (needle === "") return true;
    return (
      titleFromPath(book.path).toLowerCase().includes(needle) ||
      book.path.toLowerCase().includes(needle)
    );
  });
}

export function sortBooks(books: LibraryBook[], mode: SortMode): LibraryBook[] {
  const sorted = [...books];
  const byHash = (a: LibraryBook, b: LibraryBook) => a.hash.localeCompare(b.hash);
  switch (mode) {
    case "newest":
      sorted.sort((a, b) => b.addedAt - a.addedAt || byHash(a, b));
      break;
    case "title":
      sorted.sort(
        (a, b) =>
          titleFromPath(a.path).localeCompare(titleFromPath(b.path), undefined, {
            sensitivity: "base",
          }) || byHash(a, b),
      );
      break;
    case "size":
      sorted.sort((a, b) => b.size - a.size || byHash(a, b));
      break;
  }
  return sorted;
}
