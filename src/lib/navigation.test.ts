import { describe, expect, it, vi } from "vitest";
import {
  activeAncestors,
  adjacentLinearSection,
  clampPage,
  epubSectionLabel,
  flattenEpubToc,
  flattenPdfOutline,
  percentToPage,
  resolvePdfDestination,
  textColumnPage,
  textColumnStride,
  tocNeighbors,
  type EpubTocItem,
  type PdfDestinationDocument,
} from "./navigation";

describe("flattenEpubToc", () => {
  const toc: EpubTocItem[] = [
    { label: "Cover", href: "cover.xhtml", id: 0, subitems: [] },
    {
      label: "Part One",
      href: null,
      id: 1,
      subitems: [
        { label: "Chapter 1", href: "ch1.xhtml", id: 2, subitems: [] },
        {
          label: "Chapter 2",
          href: "ch2.xhtml",
          id: 3,
          subitems: [{ label: "Section 2.1", href: "ch2.xhtml#s1", id: 4 }],
        },
      ],
    },
  ];

  it("flattens depth-first with depth, parent keys, children and targets", () => {
    expect(flattenEpubToc(toc)).toEqual([
      { kind: "epub", key: "0", label: "Cover", depth: 0, parentKey: null, hasChildren: false, href: "cover.xhtml", epubId: 0 },
      { kind: "epub", key: "1", label: "Part One", depth: 0, parentKey: null, hasChildren: true, href: null, epubId: 1 },
      { kind: "epub", key: "1.0", label: "Chapter 1", depth: 1, parentKey: "1", hasChildren: false, href: "ch1.xhtml", epubId: 2 },
      { kind: "epub", key: "1.1", label: "Chapter 2", depth: 1, parentKey: "1", hasChildren: true, href: "ch2.xhtml", epubId: 3 },
      { kind: "epub", key: "1.1.0", label: "Section 2.1", depth: 2, parentKey: "1.1", hasChildren: false, href: "ch2.xhtml#s1", epubId: 4 },
    ]);
  });

  it("handles empty, null and malformed entries", () => {
    expect(flattenEpubToc(null)).toEqual([]);
    expect(flattenEpubToc(undefined)).toEqual([]);
    expect(flattenEpubToc([])).toEqual([]);
    const messy: EpubTocItem[] = [
      { label: "  ", href: "  " },
      { label: "Real", href: "a.xhtml", id: "bad" },
    ];
    const rows = flattenEpubToc(messy);
    expect(rows).toHaveLength(2);
    expect(rows[0]).toMatchObject({ label: "Untitled", href: null, epubId: null, hasChildren: false });
    expect(rows[1]).toMatchObject({ label: "Real", href: "a.xhtml", epubId: null });
  });
});

describe("activeAncestors", () => {
  const rows = flattenEpubToc([
    {
      label: "One",
      href: "1.xhtml",
      subitems: [
        { label: "Two", href: "2.xhtml", subitems: [{ label: "Three", href: "3.xhtml" }] },
        { label: "Sibling", href: "s.xhtml" },
      ],
    },
  ]);

  it("returns ancestors root-first", () => {
    expect(activeAncestors(rows, "0.0.0")).toEqual(["0", "0.0"]);
    expect(activeAncestors(rows, "0.0")).toEqual(["0"]);
  });

  it("returns an empty list for top-level or unknown rows", () => {
    expect(activeAncestors(rows, "0")).toEqual([]);
    expect(activeAncestors(rows, "missing")).toEqual([]);
  });
});

describe("clampPage and percentToPage", () => {
  it("clamps pages into 1..total", () => {
    expect(clampPage(0, 10)).toBe(1);
    expect(clampPage(-4, 10)).toBe(1);
    expect(clampPage(4.6, 10)).toBe(5);
    expect(clampPage(99, 10)).toBe(10);
    expect(clampPage(Number.NaN, 10)).toBe(1);
    expect(clampPage(3, 0)).toBe(1);
    expect(clampPage(3, Number.NaN)).toBe(1);
  });

  it("maps 0 to page 1, 1 to total, and rounds the middle", () => {
    expect(percentToPage(0, 10)).toBe(1);
    expect(percentToPage(1, 10)).toBe(10);
    expect(percentToPage(0.5, 10)).toBe(5);
    expect(percentToPage(0.46, 10)).toBe(5);
    expect(percentToPage(0.04, 10)).toBe(1);
    expect(percentToPage(0.96, 10)).toBe(10);
    expect(percentToPage(2, 10)).toBe(10);
    expect(percentToPage(-1, 10)).toBe(1);
    expect(percentToPage(0.5, 1)).toBe(1);
    expect(percentToPage(Number.NaN, 10)).toBe(1);
    expect(percentToPage(0.5, Number.NaN)).toBe(1);
  });
});

describe("resolvePdfDestination", () => {
  const makeDoc = () => {
    const getDestination = vi.fn(async (): Promise<unknown> => null);
    const getPageIndex = vi.fn(async () => 0);
    const doc: PdfDestinationDocument = { getDestination, getPageIndex };
    return { doc, getDestination, getPageIndex };
  };

  it("resolves a named destination through getDestination", async () => {
    const { doc, getDestination, getPageIndex } = makeDoc();
    getDestination.mockResolvedValue([{ num: 7, gen: 0 }, { name: "XYZ" }, 0, 792, null]);
    getPageIndex.mockResolvedValue(3);
    await expect(resolvePdfDestination(doc, "chapter-2", 10)).resolves.toBe(4);
    expect(getDestination).toHaveBeenCalledWith("chapter-2");
    expect(getPageIndex).toHaveBeenCalledWith({ num: 7, gen: 0 });
  });

  it("accepts an explicit destination array with a ref object", async () => {
    const { doc, getDestination, getPageIndex } = makeDoc();
    getPageIndex.mockResolvedValue(0);
    await expect(resolvePdfDestination(doc, [{ num: 1, gen: 0 }, { name: "Fit" }], 5)).resolves.toBe(1);
    expect(getDestination).not.toHaveBeenCalled();
  });

  it("treats a bare integer as a zero-based page index", async () => {
    const { doc, getPageIndex } = makeDoc();
    await expect(resolvePdfDestination(doc, [0, { name: "XYZ" }], 10)).resolves.toBe(1);
    await expect(resolvePdfDestination(doc, [9], 10)).resolves.toBe(10);
    expect(getPageIndex).not.toHaveBeenCalled();
  });

  it("rejects null, malformed and out-of-range destinations", async () => {
    const { doc, getDestination, getPageIndex } = makeDoc();
    await expect(resolvePdfDestination(doc, null, 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, undefined, 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, [], 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, { name: "nope" }, 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, [10], 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, [-1], 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, [1.5], 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, ["x"], 10)).resolves.toBeNull();
    await expect(resolvePdfDestination(doc, [{ gen: 0 }], 10)).resolves.toBeNull();
    expect(getPageIndex).not.toHaveBeenCalled();
    await expect(resolvePdfDestination(doc, [{ num: 1, gen: 0 }], 0)).resolves.toBeNull();

    // Named destination that cannot be resolved.
    getDestination.mockResolvedValue(null);
    await expect(resolvePdfDestination(doc, "missing", 10)).resolves.toBeNull();
    getDestination.mockRejectedValue(new Error("boom"));
    await expect(resolvePdfDestination(doc, "broken", 10)).resolves.toBeNull();

    // Ref object whose page index lookup fails or is invalid.
    getDestination.mockResolvedValue([{ num: 1, gen: 0 }]);
    getPageIndex.mockRejectedValue(new Error("bad ref"));
    await expect(resolvePdfDestination(doc, "bad-ref", 10)).resolves.toBeNull();
    getPageIndex.mockResolvedValue(-1);
    await expect(resolvePdfDestination(doc, "neg-ref", 10)).resolves.toBeNull();
    getPageIndex.mockResolvedValue(10);
    await expect(resolvePdfDestination(doc, "past-end", 10)).resolves.toBeNull();
  });
});

describe("flattenPdfOutline", () => {
  it("flattens nested items and keeps raw destinations out of the rows", () => {
    const destA = "named-a";
    const destB = [{ num: 4, gen: 0 }, { name: "Fit" }];
    const { rows, destinations } = flattenPdfOutline([
      {
        title: "Chapter 1",
        dest: destA,
        items: [
          { title: "Section 1.1", dest: destB, items: [] },
          { title: "Website", dest: null, url: "https://example.com", items: [] },
        ],
      },
      { title: "Group only", dest: null, items: [{ title: "Inner", dest: [2], items: [] }] },
    ]);
    expect(rows).toEqual([
      { kind: "pdf", key: "0", label: "Chapter 1", depth: 0, parentKey: null, hasChildren: true, navigable: true },
      { kind: "pdf", key: "0.0", label: "Section 1.1", depth: 1, parentKey: "0", hasChildren: false, navigable: true },
      { kind: "pdf", key: "0.1", label: "Website", depth: 1, parentKey: "0", hasChildren: false, navigable: false },
      { kind: "pdf", key: "1", label: "Group only", depth: 0, parentKey: null, hasChildren: true, navigable: false },
      { kind: "pdf", key: "1.0", label: "Inner", depth: 1, parentKey: "1", hasChildren: false, navigable: true },
    ]);
    expect(Array.from(destinations.keys())).toEqual(["0", "0.0", "1.0"]);
    expect(destinations.get("0")).toBe(destA);
    expect(destinations.get("0.0")).toBe(destB);
  });

  it("handles null or empty outlines", () => {
    expect(flattenPdfOutline(null)).toEqual({ rows: [], destinations: new Map() });
    expect(flattenPdfOutline(undefined).rows).toEqual([]);
    expect(flattenPdfOutline([]).rows).toEqual([]);
  });
});

describe("paged text column math", () => {
  const width = 600;
  const stride = textColumnStride(width); // 648

  it("uses the layoutTextPages minimum width and gap", () => {
    expect(stride).toBe(648);
    expect(textColumnStride(100)).toBe(248);
    expect(textColumnStride(Number.NaN)).toBe(248);
  });

  it("resolves columns on page 1", () => {
    expect(textColumnPage(0, 1, width, 10)).toBe(1);
    expect(textColumnPage(stride, 1, width, 10)).toBe(2);
    expect(textColumnPage(stride * 3 - 1, 1, width, 10)).toBe(3);
    expect(textColumnPage(stride * 3, 1, width, 10)).toBe(4);
  });

  it("accounts for the currently translated columns", () => {
    expect(textColumnPage(0, 3, width, 10)).toBe(3);
    expect(textColumnPage(stride, 3, width, 10)).toBe(4);
    expect(textColumnPage(-stride * 2, 3, width, 10)).toBe(1);
    expect(textColumnPage(0, 2, width, 10)).toBe(2);
  });

  it("resolves middle and last pages and clamps overshoot", () => {
    expect(textColumnPage(stride * 4, 1, width, 10)).toBe(5);
    expect(textColumnPage(stride * 9, 1, width, 10)).toBe(10);
    expect(textColumnPage(stride * 20, 1, width, 10)).toBe(10);
    expect(textColumnPage(stride * 5, 10, width, 10)).toBe(10);
    expect(textColumnPage(Number.NaN, Number.NaN, width, 3)).toBe(1);
  });
});

describe("tocNeighbors", () => {
  const rows = flattenEpubToc([
    { label: "One", href: "1.xhtml", id: 10 },
    {
      label: "Two",
      href: "2.xhtml",
      id: 20,
      subitems: [{ label: "Two A", href: "2.xhtml#a", id: 21 }],
    },
    { label: "Three", href: "3.xhtml", id: 30 },
  ]);

  it("returns the surrounding rows in flat TOC order", () => {
    const middle = tocNeighbors(rows, 21);
    expect(middle.current?.label).toBe("Two A");
    expect(middle.prev?.label).toBe("Two");
    expect(middle.next?.label).toBe("Three");
  });

  it("clamps at the first and last rows", () => {
    expect(tocNeighbors(rows, 10).prev).toBeNull();
    expect(tocNeighbors(rows, 10).next?.label).toBe("Two");
    expect(tocNeighbors(rows, 30).prev?.label).toBe("Two A");
    expect(tocNeighbors(rows, 30).next).toBeNull();
  });

  it("falls back to the first row when no active entry is known", () => {
    for (const active of [null, undefined, Number.NaN, 999]) {
      const neighbors = tocNeighbors(rows, active);
      expect(neighbors.current?.label).toBe("One");
      expect(neighbors.prev).toBeNull();
      expect(neighbors.next?.label).toBe("Two");
    }
  });

  it("returns nulls for an empty TOC", () => {
    expect(tocNeighbors([], 10)).toEqual({ current: null, prev: null, next: null });
  });
});

describe("adjacentLinearSection", () => {
  const sections = [
    { id: "cover.xhtml", linear: "no" },
    { id: "ch1.xhtml", linear: "yes" },
    { id: "insert.xhtml", linear: "no" },
    { id: "ch2.xhtml" },
    { id: "ch3.xhtml", linear: "yes" },
  ];

  it("skips non-linear sections in both directions", () => {
    expect(adjacentLinearSection(sections, 1, 1)).toBe(3);
    expect(adjacentLinearSection(sections, 3, -1)).toBe(1);
    expect(adjacentLinearSection(sections, 4, -1)).toBe(3);
  });

  it("returns null at both book ends and for an unknown index", () => {
    expect(adjacentLinearSection(sections, 1, -1)).toBeNull();
    expect(adjacentLinearSection(sections, 4, 1)).toBeNull();
    expect(adjacentLinearSection(sections, Number.NaN, 1)).toBeNull();
    expect(adjacentLinearSection([], 0, 1)).toBeNull();
  });

  it("does not enter a non-linear section at the edges", () => {
    // Index -1 mimics foliate finding the first section at open.
    expect(adjacentLinearSection(sections, -1, 1)).toBe(1);
    expect(adjacentLinearSection(sections, 5, -1)).toBe(4);
  });
});

describe("epubSectionLabel", () => {
  const sections = [
    { id: "cover.xhtml", linear: "no" },
    { id: "OEBPS/ch1.xhtml" },
    { id: "OEBPS/ch2.xhtml" },
    { id: "OEBPS/ch3.xhtml" },
  ];
  const rows = flattenEpubToc([
    { label: "Chapter One", href: "OEBPS/ch1.xhtml", id: 0 },
    {
      label: "Chapter Two",
      href: "OEBPS/ch2.xhtml",
      id: 1,
      subitems: [{ label: "Two A", href: "OEBPS/ch2.xhtml#a", id: 2 }],
    },
  ]);

  it("uses the first TOC row pointing into the section", () => {
    expect(epubSectionLabel(rows, sections, 1)).toBe("Chapter One");
    expect(epubSectionLabel(rows, sections, 2)).toBe("Chapter Two");
  });

  it("decodes hrefs and ignores fragments", () => {
    const encoded = flattenEpubToc([{ label: "A B", href: "OEBPS/a%20b.xhtml#top", id: 0 }]);
    expect(epubSectionLabel(encoded, [{ id: "OEBPS/a b.xhtml" }], 0)).toBe("A B");
  });

  it("falls back to the TOC neighbor hint, then a linear chapter number", () => {
    const hint = rows[0] ?? null;
    expect(epubSectionLabel(rows, sections, 3, hint)).toBe("Chapter One");
    expect(epubSectionLabel(rows, sections, 3)).toBe("Chapter 3");
    expect(epubSectionLabel([], sections, 1)).toBe("Chapter 1");
    expect(epubSectionLabel([], sections, 0)).toBe("Section 1");
    expect(epubSectionLabel(rows, [], 2)).toBe("Section 3");
  });
});
