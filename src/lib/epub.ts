export function stripEpubScripts(html: string): string {
  return html
    .replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi, "")
    .replace(/<script\b[^>]*\/>/gi, "")
    .replace(/\son[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, "")
    .replace(/(href|src)(\s*=\s*)(["'])\s*javascript:[^"']*\3/gi, "$1$2$3#$3");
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
