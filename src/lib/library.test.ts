import { describe, expect, it } from "vitest";
import { filterBooks, formatCounts, sortBooks, type LibraryBook } from "./library";

const books: LibraryBook[] = [
  {
    hash: "aaa",
    path: "/books/Designing Data-Intensive Applications.pdf",
    format: "pdf",
    size: 40_000_000,
    addedAt: 300,
  },
  { hash: "bbb", path: "/books/emacs-manual.epub", format: "epub", size: 2_000_000, addedAt: 100 },
  { hash: "ccc", path: "/notes/reading.md", format: "markdown", size: 12_000, addedAt: 200 },
  { hash: "ddd", path: "/notes/todo.txt", format: "txt", size: 500, addedAt: 200 },
];

describe("formatCounts", () => {
  it("counts every format, including empty ones", () => {
    expect(formatCounts(books)).toEqual({ epub: 1, pdf: 1, markdown: 1, txt: 1 });
    expect(formatCounts([books[1]])).toEqual({ epub: 1, pdf: 0, markdown: 0, txt: 0 });
    expect(formatCounts([])).toEqual({ epub: 0, pdf: 0, markdown: 0, txt: 0 });
  });
});

describe("filterBooks", () => {
  it("filters by format", () => {
    expect(filterBooks(books, "", "pdf").map((b) => b.hash)).toEqual(["aaa"]);
    expect(filterBooks(books, "", "markdown").map((b) => b.hash)).toEqual(["ccc"]);
  });

  it("matches titles and paths case-insensitively", () => {
    expect(filterBooks(books, "DATA-INTENSIVE", "all").map((b) => b.hash)).toEqual(["aaa"]);
    expect(filterBooks(books, "/notes/", "all").map((b) => b.hash)).toEqual(["ccc", "ddd"]);
    expect(filterBooks(books, "  emacs ", "all").map((b) => b.hash)).toEqual(["bbb"]);
  });

  it("combines query and format, and returns nothing when both disagree", () => {
    expect(filterBooks(books, "manual", "markdown")).toEqual([]);
    expect(filterBooks(books, "manual", "epub").map((b) => b.hash)).toEqual(["bbb"]);
  });
});

describe("sortBooks", () => {
  it("sorts newest first, breaking ties by hash", () => {
    expect(sortBooks(books, "newest").map((b) => b.hash)).toEqual(["aaa", "ccc", "ddd", "bbb"]);
  });

  it("sorts by title case-insensitively", () => {
    expect(sortBooks(books, "title").map((b) => b.hash)).toEqual(["aaa", "bbb", "ccc", "ddd"]);
  });

  it("sorts largest first", () => {
    expect(sortBooks(books, "size").map((b) => b.hash)).toEqual(["aaa", "bbb", "ccc", "ddd"]);
  });

  it("does not mutate the input", () => {
    const original = [...books];
    sortBooks(books, "title");
    expect(books).toEqual(original);
  });
});
