import { describe, expect, it } from "vitest";
import {
  buildExcerpt,
  buildTextSearchResults,
  epubResultsFromSubitems,
  epubScanProgress,
  escapeRegExp,
  findLiteralMatches,
  isSearchableQuery,
  normalizeSearchQuery,
  pdfItemsToText,
  pdfPageResults,
  SEARCH_RESULT_CAP,
} from "./search";

describe("query helpers", () => {
  it("trims and enforces the two-character minimum", () => {
    expect(normalizeSearchQuery("  hello  ")).toBe("hello");
    expect(isSearchableQuery("  a ")).toBe(false);
    expect(isSearchableQuery(" ab ")).toBe(true);
    expect(isSearchableQuery("   ")).toBe(false);
  });

  it("escapes regex metacharacters", () => {
    expect(escapeRegExp("a.b*c?[d]")).toBe("a\\.b\\*c\\?\\[d\\]");
  });
});

describe("findLiteralMatches", () => {
  it("matches case-insensitively with original offsets", () => {
    const text = "The Cat sat. A cat!";
    expect(findLiteralMatches(text, "CAT")).toEqual([
      { start: 4, end: 7 },
      { start: 15, end: 18 },
    ]);
  });

  it("treats regex characters literally", () => {
    expect(findLiteralMatches("a.b axb a.b", "a.b")).toEqual([
      { start: 0, end: 3 },
      { start: 8, end: 11 },
    ]);
    expect(findLiteralMatches("price (usd)", "(USD)")).toEqual([{ start: 6, end: 11 }]);
  });

  it("handles accents and non-ASCII text", () => {
    expect(findLiteralMatches("Un CAFÉ ici, un café là", "café")).toEqual([
      { start: 3, end: 7 },
      { start: 16, end: 20 },
    ]);
  });

  it("respects the result limit and returns nothing for empty input", () => {
    expect(findLiteralMatches("aaaa", "a", 2)).toHaveLength(2);
    expect(findLiteralMatches("aaa", "aa")).toEqual([{ start: 0, end: 2 }]);
    expect(findLiteralMatches("aaa", "   ")).toEqual([]);
    expect(findLiteralMatches("", "aa")).toEqual([]);
    expect(findLiteralMatches("abc", "zzz")).toEqual([]);
  });
});

describe("buildExcerpt", () => {
  it("clips long context with ellipses and normalizes whitespace", () => {
    const before = "word ".repeat(40);
    const after = " tail".repeat(40);
    const text = `${before}Quick   brown\nfox${after}`;
    const start = before.length;
    const end = start + "Quick   brown\nfox".length;
    const excerpt = buildExcerpt(text, start, end, 20);
    expect(excerpt.match).toBe("Quick brown fox");
    expect(excerpt.pre.startsWith("…")).toBe(true);
    expect(excerpt.pre.length).toBeLessThanOrEqual(21);
    expect(excerpt.post.endsWith("…")).toBe(true);
    expect(excerpt.post.length).toBeLessThanOrEqual(21);
  });

  it("keeps short context untouched", () => {
    expect(buildExcerpt("one two three", 4, 7)).toEqual({
      pre: "one ",
      match: "two",
      post: " three",
    });
  });

  it("clamps invalid offsets", () => {
    expect(buildExcerpt("short", -5, 999)).toEqual({
      pre: "",
      match: "short",
      post: "",
    });
    expect(buildExcerpt("short", 4, 2).match).toBe("");
  });
});

describe("buildTextSearchResults", () => {
  it("builds text targets with unique ids, labels and excerpts", () => {
    const text = "alpha beta alpha gamma alpha";
    const { results, truncated } = buildTextSearchResults(text, "alpha");
    expect(truncated).toBe(false);
    expect(results).toHaveLength(3);
    expect(results.map((r) => r.target)).toEqual([
      { kind: "text", start: 0, end: 5 },
      { kind: "text", start: 11, end: 16 },
      { kind: "text", start: 23, end: 28 },
    ]);
    expect(new Set(results.map((r) => r.id)).size).toBe(3);
    expect(results.every((r) => r.label === "")).toBe(true);
    expect(results[1].excerpt).toEqual({ pre: "alpha beta ", match: "alpha", post: " gamma alpha" });
  });

  it("caps results and reports truncation", () => {
    const text = "ab ".repeat(SEARCH_RESULT_CAP + 5);
    const { results, truncated } = buildTextSearchResults(text, "ab");
    expect(results).toHaveLength(SEARCH_RESULT_CAP);
    expect(truncated).toBe(true);
    const exact = buildTextSearchResults("ab ab", "ab", { cap: 2 });
    expect(exact.results).toHaveLength(2);
    expect(exact.truncated).toBe(false);
    const over = buildTextSearchResults("ab ab", "ab", { cap: 1 });
    expect(over.results).toHaveLength(1);
    expect(over.truncated).toBe(true);
  });

  it("returns nothing below the minimum query length", () => {
    expect(buildTextSearchResults("aaa", " a ")).toEqual({ results: [], truncated: false });
  });
});

describe("pdfItemsToText and pdfPageResults", () => {
  it("joins str items and appends newlines only for hasEOL", () => {
    const text = pdfItemsToText([
      { str: "Hello " },
      { str: "world", hasEOL: true },
      { type: "beginMarkedContent" },
      null,
      { str: "Next" },
    ]);
    expect(text).toBe("Hello world\nNext");
  });

  it("tolerates missing or malformed items", () => {
    expect(pdfItemsToText(null)).toBe("");
    expect(pdfItemsToText([undefined, 3, { str: 42, hasEOL: "yes" }])).toBe("");
  });

  it("targets the page and caps matches per page", () => {
    const { results, truncated } = pdfPageResults(7, "dog dog dog", "DOG", { cap: 2 });
    expect(truncated).toBe(true);
    expect(results).toHaveLength(2);
    expect(results[0]).toMatchObject({
      id: "pdf-7-0",
      label: "Page 7",
      target: { kind: "pdf", page: 7 },
    });
    const single = pdfPageResults(3, "a cat here", "cat", { cap: 5 });
    expect(single.results[0].excerpt).toEqual({ pre: "a ", match: "cat", post: " here" });
    expect(single.truncated).toBe(false);
  });
});

describe("epubResultsFromSubitems", () => {
  it("flattens chapter subitems with continuation ids and shared cap", () => {
    const subitems = [
      { cfi: "epubcfi(/6/2!/4/2/1:0)", excerpt: { pre: "a ", match: "hit", post: " b" } },
      { cfi: "epubcfi(/6/2!/4/2/1:10)", excerpt: { pre: "c ", match: "hit", post: " d" } },
      { cfi: 42 },
      { excerpt: { pre: "no cfi" } },
    ];
    const first = epubResultsFromSubitems(" Chapter 1 ", subitems, 0, 100);
    expect(first.count).toBe(2);
    expect(first.truncated).toBe(false);
    expect(first.results).toEqual([
      {
        id: "epub-0",
        label: "Chapter 1",
        excerpt: { pre: "a ", match: "hit", post: " b" },
        target: { kind: "epub", cfi: "epubcfi(/6/2!/4/2/1:0)" },
      },
      {
        id: "epub-1",
        label: "Chapter 1",
        excerpt: { pre: "c ", match: "hit", post: " d" },
        target: { kind: "epub", cfi: "epubcfi(/6/2!/4/2/1:10)" },
      },
    ]);

    const capped = epubResultsFromSubitems("Ch 2", subitems, 1, 2);
    expect(capped.results).toHaveLength(1);
    expect(capped.results[0].id).toBe("epub-1");
    expect(capped.count).toBe(2);
    expect(capped.truncated).toBe(true);
  });

  it("handles missing label, excerpt and malformed subitems", () => {
    expect(epubResultsFromSubitems(null, null)).toEqual({
      results: [],
      count: 0,
      truncated: false,
    });
    const { results } = epubResultsFromSubitems(undefined, [{ cfi: "x" }]);
    expect(results[0]).toMatchObject({
      label: "",
      excerpt: { pre: "", match: "", post: "" },
      target: { kind: "epub", cfi: "x" },
    });
  });
});

describe("epubScanProgress", () => {
  it("maps progress fractions to completed sections", () => {
    expect(epubScanProgress(0.5, 10)).toEqual({ done: 5, total: 10 });
    expect(epubScanProgress(0.01, 10)).toEqual({ done: 1, total: 10 });
    expect(epubScanProgress(1.5, 4)).toEqual({ done: 4, total: 4 });
  });

  it("returns null when progress or section count is unusable", () => {
    expect(epubScanProgress(0.5, 0)).toBeNull();
    expect(epubScanProgress(0.5, undefined)).toBeNull();
    expect(epubScanProgress("half", 10)).toBeNull();
  });
});
