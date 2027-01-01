import { describe, expect, it } from "vitest";
import {
  classifyPagedGesture,
  formatPercent,
  makePdfLocator,
  makeScrollLocator,
  parsePdfPage,
  parseScrollRatio,
  scrollRatio,
} from "./reader";

describe("scrollRatio", () => {
  it("is 0 when there is nothing to scroll", () => {
    expect(scrollRatio(0, 500, 500)).toBe(0);
    expect(scrollRatio(10, 400, 500)).toBe(0);
  });

  it("maps scroll position into 0..1 and clamps overscroll", () => {
    expect(scrollRatio(0, 1500, 500)).toBe(0);
    expect(scrollRatio(500, 1500, 500)).toBe(0.5);
    expect(scrollRatio(1000, 1500, 500)).toBe(1);
    expect(scrollRatio(1200, 1500, 500)).toBe(1);
    expect(scrollRatio(Number.NaN, 1500, 500)).toBe(0);
  });
});

describe("locators", () => {
  it("round-trips a ratio", () => {
    const locator = makeScrollLocator(0.423456);
    expect(locator).toBe('{"kind":"scroll","ratio":0.4235}');
    expect(parseScrollRatio(locator)).toBeCloseTo(0.4235);
  });

  it("clamps out-of-range and invalid values", () => {
    expect(parseScrollRatio(makeScrollLocator(2))).toBe(1);
    expect(parseScrollRatio(makeScrollLocator(-1))).toBe(0);
    expect(parseScrollRatio("not json", 0.3)).toBe(0.3);
    expect(parseScrollRatio('{"kind":"cfi","value":"x"}', 0.25)).toBe(0.25);
    expect(parseScrollRatio(null, 0.8)).toBe(0.8);
  });
});

describe("formatPercent", () => {
  it("prints clamped whole percentages", () => {
    expect(formatPercent(0)).toBe("0%");
    expect(formatPercent(0.425)).toBe("43%");
    expect(formatPercent(1)).toBe("100%");
    expect(formatPercent(3)).toBe("100%");
  });
});

describe("pdf locators", () => {
  it("round-trips a clamped page number", () => {
    expect(makePdfLocator(12, 300)).toBe('{"kind":"page","page":12,"total":300}');
    expect(parsePdfPage(makePdfLocator(12, 300), 0, 300)).toBe(12);
    expect(parsePdfPage('{"kind":"page","page":999}', 0, 300)).toBe(300);
    expect(parsePdfPage('{"kind":"page","page":0}', 0, 300)).toBe(1);
  });

  it("falls back to percent when the locator is missing or foreign", () => {
    expect(parsePdfPage(null, 0.5, 200)).toBe(100);
    expect(parsePdfPage("{}", 1, 200)).toBe(200);
    expect(parsePdfPage('{"kind":"scroll","ratio":0.2}', 0.5, 200)).toBe(100);
    expect(parsePdfPage("garbage", 0.5, 200)).toBe(100);
    expect(parsePdfPage(null, Number.NaN, 200)).toBe(1);
  });
});

describe("reader options", () => {
  it("round-trips and clamps values", async () => {
    const { DEFAULT_READER_OPTIONS, parseReaderOptions, serializeReaderOptions } = await import("./reader");
    const raw = serializeReaderOptions({
      mode: "scroll",
      direction: "vertical",
      fontSize: 130,
      columns: 1,
      pdfZoom: 150,
      pdfSpread: 2,
    });
    expect(parseReaderOptions(raw)).toEqual({
      mode: "scroll",
      direction: "vertical",
      fontSize: 130,
      columns: 1,
      pdfZoom: 150,
      pdfSpread: 2,
    });
    expect(parseReaderOptions(null)).toEqual(DEFAULT_READER_OPTIONS);
    expect(parseReaderOptions("garbage")).toEqual(DEFAULT_READER_OPTIONS);
    expect(parseReaderOptions('{"mode":"weird","direction":3,"fontSize":999}')).toEqual({
      mode: "paged",
      direction: "horizontal",
      fontSize: 160,
      columns: 2,
      pdfZoom: "fit-width",
      pdfSpread: 1,
    });
    expect(parseReaderOptions('{"columns":1}').columns).toBe(1);
    expect(parseReaderOptions('{"fontSize":42}').fontSize).toBe(80);
    expect(parseReaderOptions('{"fontSize":117}').fontSize).toBe(120);
    expect(parseReaderOptions('{"pdfZoom":"fit-page"}').pdfZoom).toBe("fit-page");
    expect(parseReaderOptions('{"pdfZoom":5}').pdfZoom).toBe(25);
    expect(parseReaderOptions('{"pdfZoom":999}').pdfZoom).toBe(400);
    expect(parseReaderOptions('{"pdfZoom":"huge"}').pdfZoom).toBe("fit-width");
    expect(parseReaderOptions('{"pdfSpread":9}').pdfSpread).toBe(1);
  });
});

describe("pdf zoom helpers", () => {
  it("labels fit modes and percentages", async () => {
    const { pdfZoomLabel } = await import("./reader");
    expect(pdfZoomLabel("fit-width")).toBe("Fit width");
    expect(pdfZoomLabel("fit-page")).toBe("Fit page");
    expect(pdfZoomLabel(125)).toBe("125%");
    expect(pdfZoomLabel(99.6)).toBe("100%");
  });

  it("steps numerically and from fit modes", async () => {
    const { stepPdfZoom } = await import("./reader");
    expect(stepPdfZoom(100, 100, 1)).toBe(125);
    expect(stepPdfZoom(100, 100, -1)).toBe(75);
    expect(stepPdfZoom(200, 200, 1)).toBe(250);
    expect(stepPdfZoom(40, 40, 1)).toBe(50);
    expect(stepPdfZoom(40, 40, -1)).toBe(30);
    expect(stepPdfZoom("fit-width", 118, 1)).toBe(125);
    expect(stepPdfZoom("fit-width", 118, -1)).toBe(100);
    expect(stepPdfZoom("fit-page", 62, 1)).toBe(75);
    expect(stepPdfZoom(25, 25, -1)).toBe(25);
    expect(stepPdfZoom(400, 400, 1)).toBe(400);
    expect(stepPdfZoom("fit-width", Number.NaN, 1)).toBe(125);
  });

  it("normalizes spread anchors to odd pages and clamps the tail", async () => {
    const { pdfSpreadPage } = await import("./reader");
    expect(pdfSpreadPage(4, 10, 1)).toBe(4);
    expect(pdfSpreadPage(4, 10, 2)).toBe(3);
    expect(pdfSpreadPage(5, 10, 2)).toBe(5);
    expect(pdfSpreadPage(10, 10, 2)).toBe(9);
    expect(pdfSpreadPage(9, 9, 2)).toBe(9);
    expect(pdfSpreadPage(2, 1, 2)).toBe(1);
    expect(pdfSpreadPage(0, 10, 2)).toBe(1);
  });
});

describe("effectiveEpubColumns", () => {
  it("forces a single column below phone width without touching the preference", async () => {
    const { effectiveEpubColumns } = await import("./reader");
    expect(effectiveEpubColumns(2, 360)).toBe(1);
    expect(effectiveEpubColumns(2, 759)).toBe(1);
    expect(effectiveEpubColumns(1, 360)).toBe(1);
  });

  it("honours the stored preference at tablet/desktop width", async () => {
    const { effectiveEpubColumns } = await import("./reader");
    expect(effectiveEpubColumns(2, 760)).toBe(2);
    expect(effectiveEpubColumns(2, 1200)).toBe(2);
    expect(effectiveEpubColumns(1, 1200)).toBe(1);
  });
});

describe("classifyPagedGesture", () => {
  it("turns pages on horizontal swipes past the threshold", () => {
    expect(classifyPagedGesture(-60, 5, 120)).toBe("next");
    expect(classifyPagedGesture(60, 5, 120)).toBe("prev");
    expect(classifyPagedGesture(-49, 30, 120)).toBe("next");
  });

  it("ignores diagonal, short and slow drags", () => {
    expect(classifyPagedGesture(-60, 45, 120)).toBeNull();
    expect(classifyPagedGesture(-48, 0, 120)).toBeNull();
    expect(classifyPagedGesture(-30, 2, 120)).toBeNull();
    expect(classifyPagedGesture(-30, 30, 120)).toBeNull();
  });

  it("treats quick small movements as taps only", () => {
    expect(classifyPagedGesture(3, 4, 200)).toBe("tap");
    expect(classifyPagedGesture(3, 4, 450)).toBeNull();
    expect(classifyPagedGesture(12, 0, 100)).toBeNull();
  });
});
