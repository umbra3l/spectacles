import { describe, expect, it } from "vitest";
import {
  bookmarkLabel,
  bookmarkMatches,
  bookmarkPercent,
  parseBookmarkPosition,
  type Bookmark,
} from "./bookmarks";

const pageLocator = (page: number, total: number) =>
  JSON.stringify({ kind: "page", page, total });
const cfiLocator = (cfi: string, fraction: number) =>
  JSON.stringify({ kind: "cfi", cfi, fraction });
const scrollLocator = (ratio: number) => JSON.stringify({ kind: "scroll", ratio });

function bookmark(locator: string): Bookmark {
  return {
    id: "b1",
    hash: "h1",
    locator,
    label: "Label",
    createdAt: 1,
    updatedAt: 1,
  };
}

describe("parseBookmarkPosition", () => {
  it("parses the three locator kinds", () => {
    expect(parseBookmarkPosition(pageLocator(3, 10))).toEqual({
      kind: "page",
      page: 3,
      total: 10,
      cfi: null,
      fraction: null,
    });
    expect(parseBookmarkPosition(cfiLocator("epubcfi(/6/2)", 0.25))).toEqual({
      kind: "cfi",
      page: null,
      total: null,
      cfi: "epubcfi(/6/2)",
      fraction: 0.25,
    });
    expect(parseBookmarkPosition(scrollLocator(0.5))).toEqual({
      kind: "scroll",
      page: null,
      total: null,
      cfi: null,
      fraction: 0.5,
    });
  });

  it("rejects malformed or unknown locators", () => {
    expect(parseBookmarkPosition("not json")).toBeNull();
    expect(parseBookmarkPosition("{}")).toBeNull();
    expect(parseBookmarkPosition(JSON.stringify({ kind: "page", page: 0 }))).toBeNull();
    expect(parseBookmarkPosition(JSON.stringify({ kind: "scroll" }))).toBeNull();
  });
});

describe("bookmarkPercent and bookmarkLabel", () => {
  it("derives progress from each kind", () => {
    expect(bookmarkPercent(pageLocator(3, 10))).toBeCloseTo(0.3);
    expect(bookmarkPercent(cfiLocator("epubcfi(x)", 0.4))).toBeCloseTo(0.4);
    expect(bookmarkPercent(scrollLocator(0.75))).toBeCloseTo(0.75);
    expect(bookmarkPercent("nonsense")).toBe(0);
  });

  it("builds a short label", () => {
    expect(bookmarkLabel(pageLocator(12, 100))).toBe("Page 12");
    expect(bookmarkLabel(cfiLocator("epubcfi(x)", 0.42))).toBe("42%");
    expect(bookmarkLabel(scrollLocator(0.5))).toBe("50%");
    expect(bookmarkLabel("nonsense")).toBe("Bookmark");
  });
});

describe("bookmarkMatches", () => {
  it("matches the same page for paged locators", () => {
    expect(bookmarkMatches(pageLocator(5, 20), pageLocator(5, 20))).toBe(true);
    expect(bookmarkMatches(pageLocator(5, 20), pageLocator(6, 20))).toBe(false);
  });

  it("matches EPUB by CFI or by fraction within 1%", () => {
    expect(bookmarkMatches(cfiLocator("epubcfi(/6/2)", 0.2), cfiLocator("epubcfi(/6/2)", 0.9))).toBe(
      true,
    );
    expect(bookmarkMatches(cfiLocator("epubcfi(/6/2)", 0.2), cfiLocator("epubcfi(/6/4)", 0.205))).toBe(
      true,
    );
    expect(bookmarkMatches(cfiLocator("epubcfi(/6/2)", 0.2), cfiLocator("epubcfi(/6/4)", 0.25))).toBe(
      false,
    );
  });

  it("matches scroll locators within 1%", () => {
    expect(bookmarkMatches(scrollLocator(0.5), scrollLocator(0.505))).toBe(true);
    expect(bookmarkMatches(scrollLocator(0.5), scrollLocator(0.52))).toBe(false);
  });

  it("falls back to progress when the reading mode changed", () => {
    // Paged bookmark (page 5 of 20 = 25%) vs scrolled position at 25%.
    expect(bookmarkMatches(pageLocator(5, 20), scrollLocator(0.25))).toBe(true);
    expect(bookmarkMatches(pageLocator(5, 20), scrollLocator(0.5))).toBe(false);
  });

  it("never matches malformed locators", () => {
    expect(bookmarkMatches("bad", pageLocator(1, 2))).toBe(false);
    expect(bookmarkMatches(pageLocator(1, 2), "bad")).toBe(false);
  });

  it("works on saved Bookmark records", () => {
    expect(bookmarkMatches(bookmark(pageLocator(2, 4)).locator, pageLocator(2, 4))).toBe(true);
  });
});
