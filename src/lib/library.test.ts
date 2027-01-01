import { describe, expect, it } from "vitest";
import {
  FINISHED_THRESHOLD,
  filterBooks,
  formatCounts,
  isCloudOnly,
  sortBooks,
  sortContinueReading,
  type LibraryBook,
  type ReadingProgress,
} from "./library";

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

describe("isCloudOnly", () => {
  it("is true only for rows explicitly marked as not downloaded", () => {
    expect(isCloudOnly({ downloaded: false })).toBe(true);
    expect(isCloudOnly({ downloaded: true })).toBe(false);
    expect(isCloudOnly({})).toBe(false);
  });
});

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

describe("sortContinueReading", () => {
  const entry = (percent: number, updatedAt: number): ReadingProgress => ({ percent, updatedAt });

  it("keeps started, unfinished books and drops the rest", () => {
    const progress: Record<string, ReadingProgress> = {
      aaa: entry(0.5, 100), // in progress
      bbb: entry(0, 100), // not started
      ccc: entry(FINISHED_THRESHOLD, 100), // finished
      ddd: entry(1, 100), // finished
      // eee absent entirely
    };
    const extra: LibraryBook = { hash: "eee", path: "/x.epub", format: "epub", size: 1, addedAt: 0 };
    expect(sortContinueReading([...books, extra], progress).map((b) => b.hash)).toEqual(["aaa"]);
  });

  it("orders by most recently read, not by percent", () => {
    const progress: Record<string, ReadingProgress> = {
      aaa: entry(0.9, 100),
      bbb: entry(0.2, 300),
      ccc: entry(0.5, 200),
    };
    expect(sortContinueReading(books, progress).map((b) => b.hash)).toEqual(["bbb", "ccc", "aaa"]);
  });

  it("breaks updatedAt ties by percent, then hash", () => {
    const progress: Record<string, ReadingProgress> = {
      aaa: entry(0.3, 100),
      bbb: entry(0.7, 100),
      ccc: entry(0.7, 100),
    };
    expect(sortContinueReading(books, progress).map((b) => b.hash)).toEqual(["bbb", "ccc", "aaa"]);
  });

  it("does not mutate the input array", () => {
    const progress: Record<string, ReadingProgress> = { aaa: entry(0.5, 1), bbb: entry(0.5, 2) };
    const original = [...books];
    sortContinueReading(books, progress);
    expect(books).toEqual(original);
  });
});
