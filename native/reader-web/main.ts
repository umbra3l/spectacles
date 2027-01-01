// Bundled into the Android APK's assets and hosted inside the native app's WebView.
// Mirrors the web reader's EPUB setup in src/routes/+page.svelte (openEpub).
import "../../src/lib/foliate-js/view.js";
import { buildEpubStyles, sanitizeEpubHtml } from "../../src/lib/epub";

interface SpectaclesHost {
  onReady?: () => void;
  onRelocate?: (cfi: string, fraction: number) => void;
  onError?: (message: string) => void;
  onStage?: (stage: string) => void;
}

interface FoliateRenderer extends Element {
  setStyles?: (styles: string) => void;
}

interface FoliateView extends HTMLElement {
  book?: { transformTarget?: EventTarget | null };
  renderer?: FoliateRenderer | null;
  open(book: File): Promise<void>;
  init(options: { lastLocation: string | { fraction: number } }): Promise<void>;
}

interface ReaderConfig {
  bookUrl?: unknown;
  locator?: unknown;
  percent?: unknown;
  theme?: unknown;
}

declare global {
  interface Window {
    SpectaclesHost?: SpectaclesHost;
    SpectaclesReader?: {
      open: (configJson: string) => Promise<void>;
    };
    __spectaclesReady?: boolean;
    __spectaclesFailed?: boolean;
  }
}

const loadingEl = document.getElementById("loading");
const errorEl = document.getElementById("error");
let started = false;

/** Native diagnostics (logcat tag SpectaclesEpub); best-effort only. */
function stage(value: string): void {
  try {
    window.SpectaclesHost?.onStage?.(value);
  } catch {
    // The bridge can disappear while the screen is being torn down.
  }
}

function clamp01(value: number): number {
  return Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
}

/** Same locator shape as the web reader's `parseCfi` in src/lib/epub.ts. */
function parseCfi(
  locator: string | null,
  fallbackPercent: number,
): { cfi: string | null; fraction: number } {
  const fallback = clamp01(fallbackPercent);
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
            ? clamp01(fractionValue)
            : fallback,
      };
    }
  } catch {
    // fall through to the stored percent
  }
  return { cfi: null, fraction: fallback };
}

function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  return "Couldn't open this EPUB.";
}

function showError(error: unknown): void {
  const message = errorMessage(error);
  window.__spectaclesFailed = true;
  console.error("[spectacles-reader]", error);
  if (errorEl) {
    errorEl.textContent = message;
    errorEl.hidden = false;
  }
  if (loadingEl) loadingEl.hidden = true;
  try {
    window.SpectaclesHost?.onError?.(message);
  } catch {
    // The bridge can disappear while the screen is being torn down.
  }
}

async function open(configJson: string): Promise<void> {
  if (started) return;
  started = true;
  try {
    const raw: unknown = JSON.parse(configJson);
    const config: ReaderConfig = raw && typeof raw === "object" ? (raw as ReaderConfig) : {};
    const bookUrl = typeof config.bookUrl === "string" ? config.bookUrl : "";
    const locator = typeof config.locator === "string" ? config.locator : null;
    const percent = typeof config.percent === "number" ? config.percent : 0;
    const theme = config.theme === "dark" ? "dark" : "light";
    if (!bookUrl) throw new Error("This book couldn't be opened.");
    const restored = parseCfi(locator, percent);

    await customElements.whenDefined("foliate-view");
    stage("fetch:start");
    const response = await fetch(bookUrl);
    if (!response.ok) {
      const detail = (await response.text().catch(() => "")).trim().slice(0, 200);
      throw new Error(detail || "This EPUB is missing from this device.");
    }
    const bytes = await response.arrayBuffer();
    stage(`fetched:${bytes.byteLength}`);

    const view = document.createElement("foliate-view") as FoliateView;
    view.style.display = "block";
    view.style.width = "100%";
    view.style.height = "100%";
    document.body.append(view);

    const file = new File([bytes], "book.epub", { type: "application/epub+zip" });
    await view.open(file);
    stage("opened");

    view.book?.transformTarget?.addEventListener("data", (event) => {
      const detail = (event as CustomEvent).detail as { type?: unknown; data?: unknown };
      if (detail && typeof detail.type === "string" && /html/i.test(detail.type)) {
        detail.data = Promise.resolve(detail.data).then((data: unknown) =>
          typeof data === "string" ? sanitizeEpubHtml(data) : data,
        );
      }
    });

    // One column per screen, paginated; foliate's built-in touch swipe turns pages.
    view.renderer?.setAttribute("flow", "paginated");
    view.renderer?.setAttribute("max-column-count", "1");
    view.renderer?.setStyles?.(buildEpubStyles(100, false, theme));

    view.addEventListener("relocate", (event) => {
      const detail = ((event as CustomEvent).detail ?? {}) as {
        cfi?: unknown;
        fraction?: unknown;
      };
      const cfi = typeof detail.cfi === "string" ? detail.cfi : "";
      const fraction =
        typeof detail.fraction === "number" && Number.isFinite(detail.fraction)
          ? clamp01(detail.fraction)
          : 0;
      window.SpectaclesHost?.onRelocate?.(cfi, fraction);
    });

    await view.init(
      restored.cfi
        ? { lastLocation: restored.cfi }
        : { lastLocation: { fraction: restored.fraction } },
    );
    stage("init:done");
    window.__spectaclesReady = true;
    if (loadingEl) loadingEl.hidden = true;
  } catch (error) {
    showError(error);
  }
}

window.SpectaclesReader = { open };
stage("ready");
try {
  window.SpectaclesHost?.onReady?.();
} catch (error) {
  showError(error);
}
