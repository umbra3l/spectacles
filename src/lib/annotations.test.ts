import { describe, expect, it } from "vitest";
import {
  clipAnnotationQuote,
  escapeTextHtml,
  findQuoteInText,
  parseAnnotationLocator,
  resolveTextOffsets,
} from "./annotations";

describe("parseAnnotationLocator", () => {
  it("parses text locators and clamps values", () => {
    const locator = parseAnnotationLocator(
      '{"kind":"text","start":4.9,"end":9,"percent":2,"prefix":"pre","suffix":7}',
    );
    expect(locator).toEqual({ kind: "text", start: 4, end: 9, percent: 1, prefix: "pre", suffix: "" });
    expect(parseAnnotationLocator('{"kind":"text","start":5,"end":5}')).toBeNull();
    expect(parseAnnotationLocator('{"kind":"text","start":"a","end":5}')).toBeNull();
  });

  it("parses pdf locators and clamps rectangles", () => {
    const locator = parseAnnotationLocator(
      '{"kind":"pdf","page":3.4,"percent":-1,"rects":[{"x":0.1,"y":0.2,"w":0.3,"h":0.4},{"x":0.9,"y":0.9,"w":0.5,"h":0.5},{"x":1,"y":2,"w":0,"h":1},"bad",{"x":0.5,"y":0.5,"w":-0.1,"h":0.2}]}',
    );
    expect(locator).toEqual({
      kind: "pdf",
      page: 3,
      percent: 0,
      rects: [
        { x: 0.1, y: 0.2, w: 0.3, h: 0.4 },
        { x: 0.9, y: 0.9, w: 0.1, h: 0.1 },
      ],
    });
    expect(parseAnnotationLocator('{"kind":"pdf","page":0,"rects":[]}')).toBeNull();
    expect(parseAnnotationLocator('{"kind":"pdf","page":1,"rects":[]}')).toBeNull();
  });

  it("parses epub locators", () => {
    expect(
      parseAnnotationLocator('{"kind":"epub","cfi":"epubcfi(/6/4!/4/2)","fraction":0.4}'),
    ).toEqual({ kind: "epub", cfi: "epubcfi(/6/4!/4/2)", fraction: 0.4 });
    expect(parseAnnotationLocator('{"kind":"epub","cfi":"  ","fraction":0.4}')).toBeNull();
  });

  it("rejects garbage", () => {
    expect(parseAnnotationLocator("not json")).toBeNull();
    expect(parseAnnotationLocator("null")).toBeNull();
    expect(parseAnnotationLocator('{"kind":"scroll","ratio":0.5}')).toBeNull();
  });
});

describe("text quote helpers", () => {
  const text = "alpha beta gamma beta delta beta omega";
  it("finds the quote occurrence nearest the percent position", () => {
    expect(findQuoteInText(text, "beta", 0)).toEqual({ start: 6, end: 10 });
    expect(findQuoteInText(text, "beta", 0.5)).toEqual({ start: 17, end: 21 });
    expect(findQuoteInText(text, "beta", 1)).toEqual({ start: 28, end: 32 });
    expect(findQuoteInText(text, "missing", 0.5)).toBeNull();
    expect(findQuoteInText(text, "   ", 0.5)).toBeNull();
  });

  it("uses stored offsets when the text still matches, otherwise falls back to the quote", () => {
    expect(
      resolveTextOffsets(text, "gamma", {
        kind: "text",
        start: 11,
        end: 16,
        percent: 0.4,
        prefix: "",
        suffix: "",
      }),
    ).toEqual({ start: 11, end: 16 });
    expect(
      resolveTextOffsets(text, "delta", {
        kind: "text",
        start: 999,
        end: 1003,
        percent: 0.6,
        prefix: "",
        suffix: "",
      }),
    ).toEqual({ start: 22, end: 27 });
  });

  it("clips oversized quotes and escapes html", () => {
    expect(clipAnnotationQuote("abc")).toBe("abc");
    expect(clipAnnotationQuote("x".repeat(4500))).toHaveLength(4000);
    expect(escapeTextHtml("<b>a & b</b>")).toBe("&lt;b&gt;a &amp; b&lt;/b&gt;");
  });
});
