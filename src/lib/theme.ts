export type ThemeMode = "auto" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";

export const THEME_KEY = "spectacles.theme";

export function parseTheme(raw: string | null | undefined): ThemeMode {
  return raw === "light" || raw === "dark" ? raw : "auto";
}

/** The theme actually in effect: explicit choice wins, otherwise the OS preference. */
export function resolveTheme(mode: ThemeMode, prefersDark: boolean): ResolvedTheme {
  if (mode === "auto") return prefersDark ? "dark" : "light";
  return mode;
}

/**
 * Reflect the choice on <html>. "auto" removes the attribute so the
 * prefers-color-scheme media query in app.css takes over.
 */
export function applyTheme(mode: ThemeMode): void {
  if (typeof document === "undefined") return;
  if (mode === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = mode;
}
