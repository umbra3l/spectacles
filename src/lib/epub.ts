import DOMPurify, { type Config } from "dompurify";

/** CSP injected into every sanitized EPUB document as a second line of defence. */
export const EPUB_CSP =
  "script-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'";

/**
 * Restrictive DOMPurify profile for untrusted EPUB markup: keep book content and
 * styles, drop anything that can run code, embed active content or submit data.
 */
export const EPUB_SANITIZE_CONFIG: Config = {
  WHOLE_DOCUMENT: true,
  FORBID_TAGS: [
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
  ],
  FORBID_ATTR: ["srcdoc", "action", "formaction", "formtarget", "ping"],
};

/** Insert the CSP meta tag at the start of <head>, creating one when missing. */
export function injectEpubCsp(html: string): string {
  // Self-closing keeps the tag well-formed if the document is served as XHTML.
  const meta = `<meta http-equiv="Content-Security-Policy" content="${EPUB_CSP}" />`;
  const head = /<head\b([^>]*?)(\/?)>/i.exec(html);
  if (head) {
    const open = `<head${head[1].replace(/\s+$/, "")}>`;
    const inserted = head[2] === "/" ? `${open}${meta}</head>` : `${open}${meta}`;
    return `${html.slice(0, head.index)}${inserted}${html.slice(head.index + head[0].length)}`;
  }
  const root = /<html\b[^>]*>/i.exec(html);
  if (root) {
    const at = root.index + root[0].length;
    return `${html.slice(0, at)}<head>${meta}</head>${html.slice(at)}`;
  }
  return `<head>${meta}</head>${html}`;
}

/**
 * Sanitize an EPUB chapter document before foliate-js serves it to its iframe.
 * Must run in a DOM (browser/WebView); in node DOMPurify has no sanitizer, so fail closed.
 */
export function sanitizeEpubHtml(html: string): string {
  if (!DOMPurify.isSupported || typeof DOMPurify.sanitize !== "function") {
    throw new Error("sanitizeEpubHtml requires a DOM");
  }
  const clean = DOMPurify.sanitize(html, { ...EPUB_SANITIZE_CONFIG, RETURN_DOM: true });
  if (!clean) return injectEpubCsp("");
  // Foliate serves chapters with the book's MIME type (often application/xhtml+xml), so
  // re-serialize as well-formed XHTML instead of DOMPurify's HTML-only serialization.
  const xhtml = new XMLSerializer().serializeToString(clean);
  return injectEpubCsp(xhtml);
}

export function makeCfiLocator(cfi: string, fraction: number): string {
  const ratio = Number.isFinite(fraction) ? Math.min(1, Math.max(0, fraction)) : 0;
  return JSON.stringify({ kind: "cfi", cfi, fraction: Number(ratio.toFixed(4)) });
}

export function parseCfi(
  locator: string | null | undefined,
  fallbackPercent: number,
): { cfi: string | null; fraction: number } {
  const fallback = Number.isFinite(fallbackPercent)
    ? Math.min(1, Math.max(0, fallbackPercent))
    : 0;
  if (!locator) return { cfi: null, fraction: fallback };
  try {
    const parsed: unknown = JSON.parse(locator);
    if (parsed && typeof parsed === "object" && (parsed as { kind?: unknown }).kind === "cfi") {
      const cfiValue = (parsed as { cfi?: unknown }).cfi;
      const fractionValue = (parsed as { fraction?: unknown }).fraction;
      return {
        cfi: typeof cfiValue === "string" && cfiValue.length > 0 ? cfiValue : null,
        fraction:
          typeof fractionValue === "number" && Number.isFinite(fractionValue)
            ? Math.min(1, Math.max(0, fractionValue))
            : fallback,
      };
    }
  } catch {
    // fall through to the stored percent
  }
  return { cfi: null, fraction: fallback };
}

/** Styles injected into foliate-js's paginated iframe. */
export const EPUB_STYLES = `
@namespace epub "http://www.idpf.org/2007/ops";
html { color-scheme: light dark; }
body {
  background: #f2f3f1;
  color: #101418;
  font-family: Georgia, "Iowan Old Style", "Palatino Linotype", "DejaVu Serif", serif !important;
  line-height: 1.55;
  margin: 0 !important;
  padding: 0 !important;
}
p, li, blockquote, dd {
  line-height: 1.55;
  text-align: justify;
  -webkit-hyphens: auto;
  hyphens: auto;
  widows: 2;
}
h1, h2, h3, h4 { line-height: 1.2; text-align: left; }
a:link { color: #002fa7; }
pre { white-space: pre-wrap !important; font-family: "IBM Plex Mono", monospace; }
img, svg { max-width: 100%; height: auto; }
@media (prefers-color-scheme: dark) {
  body { background: #101418; color: #f2f3f1; }
  a:link { color: #7ea2ff; }
}
`;

export function buildEpubStyles(fontSize: number, vertical: boolean): string {
  const size = Number.isFinite(fontSize)
    ? Math.min(160, Math.max(80, Math.round(fontSize / 10) * 10))
    : 100;
  const readingMode = vertical
    ? "html, body { writing-mode: vertical-rl !important; }\n"
    : "";
  return `${readingMode}${EPUB_STYLES}\nbody { font-size: ${size}% !important; }\n`;
}
