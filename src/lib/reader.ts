function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

/** Fraction scrolled from 0 to 1; short content that cannot scroll is 0. */
export function scrollRatio(scrollTop: number, scrollHeight: number, clientHeight: number): number {
  const max = scrollHeight - clientHeight;
  if (!(max > 0)) return 0;
  return clamp01(scrollTop / max);
}

export function makeScrollLocator(ratio: number): string {
  return JSON.stringify({ kind: "scroll", ratio: Number(clamp01(ratio).toFixed(4)) });
}

export function parseScrollRatio(locator: string | null | undefined, fallback = 0): number {
  if (!locator) return clamp01(fallback);
  try {
    const parsed: unknown = JSON.parse(locator);
    if (parsed && typeof parsed === "object" && "ratio" in parsed) {
      const ratio = (parsed as { ratio?: unknown }).ratio;
      if (typeof ratio === "number" && Number.isFinite(ratio)) return clamp01(ratio);
    }
  } catch {
    // fall through to the stored percent
  }
  return clamp01(fallback);
}

export function formatPercent(ratio: number): string {
  return `${Math.round(clamp01(ratio) * 100)}%`;
}

export function makePdfLocator(page: number, totalPages: number): string {
  const total = Math.max(1, Math.round(totalPages));
  const clamped = Math.min(total, Math.max(1, Math.round(page)));
  return JSON.stringify({ kind: "page", page: clamped, total });
}

export function parsePdfPage(
  locator: string | null | undefined,
  fallbackPercent: number,
  totalPages: number,
): number {
  const total = Math.max(1, Math.floor(totalPages));
  if (locator) {
    try {
      const parsed: unknown = JSON.parse(locator);
      if (parsed && typeof parsed === "object" && (parsed as { kind?: unknown }).kind === "page") {
        const page = (parsed as { page?: unknown }).page;
        if (typeof page === "number" && Number.isFinite(page)) {
          return Math.min(total, Math.max(1, Math.round(page)));
        }
      }
    } catch {
      // fall through to the stored percent
    }
  }
  const ratio = Number.isFinite(fallbackPercent) ? Math.min(1, Math.max(0, fallbackPercent)) : 0;
  return Math.min(total, Math.max(1, Math.round(ratio * total) || 1));
}

export type ReadingMode = "paged" | "scroll";
export type ReadingDirection = "horizontal" | "vertical";
/** PDF zoom: fit the column width, fit the whole page, or an explicit percentage. */
export type PdfZoom = "fit-width" | "fit-page" | number;
export const PDF_ZOOM_MIN = 25;
export const PDF_ZOOM_MAX = 400;
export const PDF_CSS_UNITS_PER_POINT = 96 / 72;

export interface ReaderOptions {
  /** Paged (next/prev) or continuous scroll, for formats that support both. */
  mode: ReadingMode;
  direction: ReadingDirection;
  /** Text size percentage, clamped to 80..160 in steps of 10. */
  fontSize: number;
  /** EPUB columns in paged mode: 1 (single) or 2 (spread). */
  columns: 1 | 2;
  pdfZoom: PdfZoom;
  /** PDF paged layout: 1 (single) or 2 (spread). */
  pdfSpread: 1 | 2;
}

export const DEFAULT_READER_OPTIONS: ReaderOptions = {
  mode: "paged",
  direction: "horizontal",
  fontSize: 100,
  columns: 2,
  pdfZoom: "fit-width",
  pdfSpread: 1,
};

export function pdfZoomLabel(zoom: PdfZoom): string {
  if (zoom === "fit-width") return "Fit width";
  if (zoom === "fit-page") return "Fit page";
  return `${Math.round(zoom)}%`;
}

/** Step PDF zoom through ~25% increments (50% above 200), starting from the current effective zoom for fit modes. */
export function stepPdfZoom(zoom: PdfZoom, effectivePercent: number, direction: 1 | -1): PdfZoom {
  const base =
    typeof zoom === "number"
      ? zoom
      : Number.isFinite(effectivePercent) && effectivePercent > 0
        ? effectivePercent
        : 100;
  const step = base >= 200 ? 50 : base >= 50 ? 25 : 10;
  const snapped = Math.round(base / step) * step;
  const projected =
    direction > 0
      ? snapped <= base + 0.5
        ? snapped + step
        : snapped
      : snapped >= base - 0.5
        ? snapped - step
        : snapped;
  return Math.min(PDF_ZOOM_MAX, Math.max(PDF_ZOOM_MIN, Math.round(projected)));
}

/** First page of the spread that contains `page` (odd pages start a spread). */
export function pdfSpreadPage(page: number, total: number, spread: 1 | 2): number {
  const clamped = total > 0 ? Math.min(total, Math.max(1, Math.round(page))) : Math.max(1, Math.round(page));
  if (spread !== 2) return clamped;
  const anchor = clamped % 2 === 1 ? clamped : clamped - 1;
  if (total <= 0) return anchor;
  return Math.min(anchor, total % 2 === 1 ? total : Math.max(1, total - 1));
}

export function parseReaderOptions(raw: string | null | undefined): ReaderOptions {
  if (!raw) return { ...DEFAULT_READER_OPTIONS };
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return { ...DEFAULT_READER_OPTIONS };
    const value = parsed as Record<string, unknown>;
    const fontSize =
      typeof value.fontSize === "number" && Number.isFinite(value.fontSize)
        ? Math.min(160, Math.max(80, Math.round(value.fontSize / 10) * 10))
        : 100;
    const pdfZoom: PdfZoom =
      value.pdfZoom === "fit-page" || value.pdfZoom === "fit-width"
        ? value.pdfZoom
        : typeof value.pdfZoom === "number" && Number.isFinite(value.pdfZoom)
          ? Math.min(PDF_ZOOM_MAX, Math.max(PDF_ZOOM_MIN, Math.round(value.pdfZoom)))
          : "fit-width";
    return {
      mode: value.mode === "scroll" ? "scroll" : "paged",
      direction: value.direction === "vertical" ? "vertical" : "horizontal",
      fontSize,
      columns: value.columns === 1 ? 1 : 2,
      pdfZoom,
      pdfSpread: value.pdfSpread === 2 ? 2 : 1,
    };
  } catch {
    return { ...DEFAULT_READER_OPTIONS };
  }
}

export function serializeReaderOptions(options: ReaderOptions): string {
  return JSON.stringify(options);
}

/** Phone-width viewports get a single EPUB column; the stored preference is kept. */
export function effectiveEpubColumns(preference: 1 | 2, viewportWidth: number): 1 | 2 {
  return viewportWidth < 760 ? 1 : preference;
}

export type PagedGesture = "next" | "prev" | "tap" | null;

/** Classify a completed paged-mode pointer gesture into swipe/tap intent. */
export function classifyPagedGesture(dx: number, dy: number, elapsedMs: number): PagedGesture {
  if (Math.abs(dx) > 48 && Math.abs(dx) > Math.abs(dy) * 1.5) return dx < 0 ? "next" : "prev";
  if (Math.abs(dx) < 12 && Math.abs(dy) < 12 && elapsedMs < 400) return "tap";
  return null;
}
