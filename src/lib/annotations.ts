export interface Annotation {
  /** UUID assigned on creation; stable across devices for sync. */
  id: string;
  hash: string;
  locator: string;
  quote: string;
  note: string;
  createdAt: number;
  updatedAt: number;
}

export interface TextAnnotationLocator {
  kind: "text";
  start: number;
  end: number;
  percent: number;
  prefix: string;
  suffix: string;
}

export interface PdfRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PdfAnnotationLocator {
  kind: "pdf";
  page: number;
  rects: PdfRect[];
  percent: number;
}

export interface EpubAnnotationLocator {
  kind: "epub";
  cfi: string;
  fraction: number;
}

export type AnnotationLocator = TextAnnotationLocator | PdfAnnotationLocator | EpubAnnotationLocator;

export const MAX_ANNOTATION_QUOTE = 4_000;
const MAX_PDF_RECTS = 400;

function clamp01(value: number, fallback = 0): number {
  return Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : fallback;
}

function round4(value: number): number {
  return Math.round(value * 10_000) / 10_000;
}

export function clipAnnotationQuote(raw: string): string {
  return raw.length > MAX_ANNOTATION_QUOTE ? raw.slice(0, MAX_ANNOTATION_QUOTE) : raw;
}

/** Escape plain text for {@html}; used so highlights can wrap text nodes safely. */
export function escapeTextHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

export function parseAnnotationLocator(raw: string): AnnotationLocator | null {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!value || typeof value !== "object") return null;
  const data = value as Record<string, unknown>;
  if (data.kind === "text") {
    if (
      typeof data.start !== "number" ||
      typeof data.end !== "number" ||
      !Number.isFinite(data.start) ||
      !Number.isFinite(data.end)
    ) {
      return null;
    }
    const start = Math.max(0, Math.floor(data.start));
    const end = Math.max(0, Math.floor(data.end));
    if (end <= start) return null;
    return {
      kind: "text",
      start,
      end,
      percent: clamp01(typeof data.percent === "number" ? data.percent : 0),
      prefix: typeof data.prefix === "string" ? data.prefix : "",
      suffix: typeof data.suffix === "string" ? data.suffix : "",
    };
  }
  if (data.kind === "pdf") {
    if (typeof data.page !== "number" || !Number.isFinite(data.page)) return null;
    const page = Math.round(data.page);
    if (page < 1) return null;
    const rawRects = Array.isArray(data.rects) ? data.rects.slice(0, MAX_PDF_RECTS) : [];
    const rects: PdfRect[] = [];
    for (const item of rawRects) {
      if (!item || typeof item !== "object") continue;
      const r = item as Record<string, unknown>;
      if (
        typeof r.x !== "number" ||
        typeof r.y !== "number" ||
        typeof r.w !== "number" ||
        typeof r.h !== "number" ||
        ![r.x, r.y, r.w, r.h].every(Number.isFinite)
      ) {
        continue;
      }
      const x = clamp01(r.x);
      const y = clamp01(r.y);
      const w = clamp01(r.x + r.w) - x;
      const h = clamp01(r.y + r.h) - y;
      if (w <= 0 || h <= 0) continue;
      rects.push({ x: round4(x), y: round4(y), w: round4(w), h: round4(h) });
    }
    if (rects.length === 0) return null;
    return {
      kind: "pdf",
      page,
      rects,
      percent: clamp01(typeof data.percent === "number" ? data.percent : 0),
    };
  }
  if (data.kind === "epub") {
    const cfi = typeof data.cfi === "string" ? data.cfi.trim() : "";
    if (!cfi) return null;
    return {
      kind: "epub",
      cfi,
      fraction: clamp01(typeof data.fraction === "number" ? data.fraction : 0),
    };
  }
  return null;
}

/** Locate `quote` in `text`, preferring the occurrence closest to `percent` through the text. */
export function findQuoteInText(
  text: string,
  quote: string,
  percent: number,
): { start: number; end: number } | null {
  const needle = quote.trim();
  if (!needle || needle.length > text.length) return null;
  const target = clamp01(percent) * text.length;
  let best: { start: number; end: number } | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  let from = 0;
  while (from <= text.length) {
    const index = text.indexOf(needle, from);
    if (index === -1) break;
    const distance = Math.abs(index + needle.length / 2 - target);
    if (distance < bestDistance) {
      bestDistance = distance;
      best = { start: index, end: index + needle.length };
    }
    from = index + 1;
  }
  return best;
}

/** Resolve a text annotation against the current container text, falling back to a quote search after edits. */
export function resolveTextOffsets(
  text: string,
  quote: string,
  locator: TextAnnotationLocator,
): { start: number; end: number } | null {
  if (
    locator.start >= 0 &&
    locator.end <= text.length &&
    locator.end > locator.start &&
    text.slice(locator.start, locator.end) === quote
  ) {
    return { start: locator.start, end: locator.end };
  }
  return findQuoteInText(text, quote, locator.percent);
}
