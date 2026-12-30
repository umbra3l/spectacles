import { titleFromPath, type BookFormat } from "./format";

export interface LibraryBook {
  hash: string;
  path: string;
  format: BookFormat;
  size: number;
  addedAt: number;
}

export type SortMode = "newest" | "title" | "size";
export type FormatFilter = BookFormat | "all";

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
