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

export interface ReaderOptions {
  /** Paged (next/prev) or continuous scroll, for formats that support both. */
  mode: ReadingMode;
  direction: ReadingDirection;
  /** Text size percentage, clamped to 80..160 in steps of 10. */
  fontSize: number;
  /** EPUB columns in paged mode: 1 (single) or 2 (spread). */
  columns: 1 | 2;
}

export const DEFAULT_READER_OPTIONS: ReaderOptions = {
  mode: "paged",
  direction: "horizontal",
  fontSize: 100,
  columns: 2,
};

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
    return {
      mode: value.mode === "scroll" ? "scroll" : "paged",
      direction: value.direction === "vertical" ? "vertical" : "horizontal",
      fontSize,
      columns: value.columns === 1 ? 1 : 2,
    };
  } catch {
    return { ...DEFAULT_READER_OPTIONS };
  }
}

export function serializeReaderOptions(options: ReaderOptions): string {
  return JSON.stringify(options);
}
