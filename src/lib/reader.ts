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
