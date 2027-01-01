import { describe, expect, it } from "vitest";
import {
  EPUB_CSP,
  EPUB_SANITIZE_CONFIG,
  injectEpubCsp,
  makeCfiLocator,
  parseCfi,
  sanitizeEpubHtml,
} from "./epub";

describe("EPUB sanitization profile", () => {
  it("forbids active, embedded, form and document-metadata tags", () => {
    const forbidden = EPUB_SANITIZE_CONFIG.FORBID_TAGS ?? [];
    for (const tag of [
      "script",
      "iframe",
      "object",
      "embed",
      "form",
      "input",
      "button",
      "textarea",
      "select",
      "base",
      "link",
      "meta",
    ]) {
      expect(forbidden).toContain(tag);
    }
  });

  it("forbids attributes that inject documents, submit forms or beacon", () => {
    const forbidden = EPUB_SANITIZE_CONFIG.FORBID_ATTR ?? [];
    for (const attr of ["srcdoc", "action", "formaction", "formtarget", "ping"]) {
      expect(forbidden).toContain(attr);
    }
  });

  it("keeps the default allow-list and sanitizes whole documents", () => {
    expect(EPUB_SANITIZE_CONFIG.WHOLE_DOCUMENT).toBe(true);
    expect(EPUB_SANITIZE_CONFIG.ALLOWED_TAGS).toBeUndefined();
    expect(EPUB_SANITIZE_CONFIG.ADD_TAGS).toBeUndefined();
    expect(EPUB_SANITIZE_CONFIG.ALLOW_UNKNOWN_PROTOCOLS).toBeUndefined();
  });

  // vitest runs in node, where DOMPurify has no DOM and no sanitize(); the browser/WebView
  // path is the real sanitizer. Adversarial fixtures (nested svg/script, iframe srcdoc,
  // form action, malformed <script>, onerror=, javascript: href) are covered by DOMPurify
  // plus the FORBID lists above and must be checked in a real WebView.
  it("fails closed instead of returning unsanitized markup without a DOM", () => {
    expect(() => sanitizeEpubHtml("<p>Hi</p>")).toThrow(/DOM/);
  });
});

describe("injectEpubCsp", () => {
  const meta = `<meta http-equiv="Content-Security-Policy" content="${EPUB_CSP}" />`;

  it("inserts the CSP meta first inside an existing head", () => {
    const html = '<html xmlns="http://www.w3.org/1999/xhtml"><head><style>p{}</style></head><body><p>Hi</p></body></html>';
    const clean = injectEpubCsp(html);
    expect(clean).toContain(`<head>${meta}<style>p{}</style></head>`);
    expect(clean.match(/Content-Security-Policy/g)).toHaveLength(1);
    expect(EPUB_CSP).toBe("script-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'");
  });

  it("keeps head attributes and expands a self-closing head", () => {
    expect(injectEpubCsp('<html><head lang="en"><title>x</title></head></html>')).toContain(
      `<head lang="en">${meta}<title>x</title></head>`,
    );
    expect(injectEpubCsp('<html><head /></html>')).toContain(`<head>${meta}</head></html>`);
  });

  it("adds a head when the document has none", () => {
    expect(injectEpubCsp("<html><body><p>Hi</p></body></html>")).toBe(
      `<html><head>${meta}</head><body><p>Hi</p></body></html>`,
    );
    expect(injectEpubCsp("<p>Hi</p>")).toBe(`<head>${meta}</head><p>Hi</p>`);
  });

  it("does not mistake header markup for a head", () => {
    expect(injectEpubCsp("<header>Hi</header>")).toBe(`<head>${meta}</head><header>Hi</header>`);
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

describe("buildEpubStyles", () => {
  it("injects text size and optional vertical writing", async () => {
    const { buildEpubStyles } = await import("./epub");
    const horizontal = buildEpubStyles(120, false);
    expect(horizontal).toContain("font-size: 120%");
    expect(horizontal).not.toContain("writing-mode: vertical-rl");
    const vertical = buildEpubStyles(85, true);
    expect(vertical).toContain("writing-mode: vertical-rl");
    expect(vertical).toContain("font-size: 90%");
    expect(buildEpubStyles(999, false)).toContain("font-size: 160%");
  });

  it("defaults to auto (media query) and applies explicit theme overrides", async () => {
    const { buildEpubStyles } = await import("./epub");
    const auto = buildEpubStyles(100, false);
    expect(auto).toContain("prefers-color-scheme: dark");
    expect(auto).not.toContain("color-scheme: light;");
    const dark = buildEpubStyles(100, false, "dark");
    expect(dark).toContain("color-scheme: dark;");
    expect(dark).toContain("background: #1b1f23 !important");
    const light = buildEpubStyles(100, false, "light");
    expect(light).toContain("color-scheme: light;");
    expect(light).toContain("background: #f8faf8 !important");
  });
});
