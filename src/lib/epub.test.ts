import { describe, expect, it } from "vitest";
import { makeCfiLocator, parseCfi, stripEpubScripts } from "./epub";

describe("stripEpubScripts", () => {
  it("removes script blocks, inline handlers and javascript: urls", () => {
    const html =
      '<html><head><script src="evil.js"></script><style>p{}</style></head>' +
      '<body onload="steal()"><p onclick="x()">Hi</p><a href="javascript:alert(1)">link</a>' +
      "<script>alert(2)</script></body></html>";
    const clean = stripEpubScripts(html);
    expect(clean).not.toMatch(/<script/i);
    expect(clean).not.toMatch(/onload|onclick/i);
    expect(clean).not.toMatch(/javascript:/i);
    expect(clean).toContain("<style>p{}</style>");
    expect(clean).toContain(">Hi<");
    expect(clean).toContain(">link<");
  });

  it("leaves normal content untouched", () => {
    const html = '<p class="lead">Hello <em>world</em></p>';
    expect(stripEpubScripts(html)).toBe(html);
  });
});

describe("CFI locators", () => {
  it("round-trips cfi and fraction", () => {
    const locator = makeCfiLocator("epubcfi(/6/4!/4/2/2)", 0.37891);
    expect(locator).toBe('{"kind":"cfi","cfi":"epubcfi(/6/4!/4/2/2)","fraction":0.3789}');
    expect(parseCfi(locator, 0)).toEqual({ cfi: "epubcfi(/6/4!/4/2/2)", fraction: 0.3789 });
  });

  it("falls back to percent for foreign or broken locators", () => {
    expect(parseCfi(null, 0.25)).toEqual({ cfi: null, fraction: 0.25 });
    expect(parseCfi('{"kind":"page","page":3}', 0.4)).toEqual({ cfi: null, fraction: 0.4 });
    expect(parseCfi('{"kind":"cfi","cfi":"","fraction":2}', 0.1)).toEqual({
      cfi: null,
      fraction: 1,
    });
    expect(parseCfi("not json", 5)).toEqual({ cfi: null, fraction: 1 });
  });
});
