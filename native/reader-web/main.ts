// Bundled into the Android APK's assets and hosted inside the native app's WebView.
// Mirrors the web reader's EPUB setup in src/routes/+page.svelte (openEpub).
import "../../src/lib/foliate-js/view.js";
import { buildEpubStyles, sanitizeEpubHtml } from "../../src/lib/epub";

interface SpectaclesHost {
  onReady?: () => void;
  onRelocate?: (cfi: string, fraction: number) => void;
  onError?: (message: string) => void;
  onStage?: (stage: string) => void;
  onDebug?: (json: string) => void;
}

interface FoliateRenderer extends Element {
  setStyles?: (styles: string) => void;
  getContents?: () => Array<{ doc?: Document | null; index?: number }>;
}

interface FoliateView extends HTMLElement {
  book?: { transformTarget?: EventTarget | null; sections?: unknown[] };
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

function debug(payload: Record<string, unknown>, level: "log" | "error" = "log"): void {
  try {
    const json = JSON.stringify(payload);
    console[level]("[spectacles-reader] debug: " + json);
    window.SpectaclesHost?.onDebug?.(json);
  } catch {
    // Diagnostics are best-effort; never let them break reading.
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

type Rgba = [number, number, number, number];

const THEME_INK = { dark: "#e8ebe9", light: "#1b211e" } as const;
const THEME_BG = { dark: "#1b1f23", light: "#f8faf8" } as const;
const THEME_LINK = { dark: "#4cc5a1", light: "#0e6f5c" } as const;

function parseRgba(value: string | null | undefined): Rgba | null {
  const match = /^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,/\s]+([\d.]+))?\s*\)$/i.exec(
    (value ?? "").trim(),
  );
  if (!match) return null;
  return [Number(match[1]), Number(match[2]), Number(match[3]), match[4] === undefined ? 1 : Number(match[4])];
}

function luminance([r, g, b]: Rgba): number {
  const channel = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function effectiveBackground(value: string | null | undefined, theme: string): Rgba {
  const fallback: Rgba = theme === "dark" ? [27, 31, 35, 1] : [248, 250, 248, 1];
  const bg = parseRgba(value);
  if (!bg || bg[3] <= 0) return fallback;
  const a = Math.min(1, bg[3]);
  return [bg[0] * a + fallback[0] * (1 - a), bg[1] * a + fallback[1] * (1 - a), bg[2] * a + fallback[2] * (1 - a), 1];
}

/** WCAG-style contrast ratio between a computed CSS colour and a parsed page background. */
function contrastRatio(foreground: string | null | undefined, background: Rgba): number | null {
  const fg = parseRgba(foreground);
  if (!fg) return null;
  const a = fg[3];
  const mixed: Rgba = [
    fg[0] * a + background[0] * (1 - a),
    fg[1] * a + background[1] * (1 - a),
    fg[2] * a + background[2] * (1 - a),
    1,
  ];
  const l1 = luminance(mixed);
  const l2 = luminance(background);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

interface LiveCheck {
  diag: Record<string, unknown>;
  doc: Document | null;
  hasDoc: boolean;
  textLen: number;
  bad: boolean;
}

/** Snapshot of what foliate actually rendered into its chapter iframe. */
function collect(view: FoliateView, theme: string, attempt: number): LiveCheck {
  const renderer = view.renderer;
  const sections = view.book?.sections;
  const hasGetContents = typeof renderer?.getContents === "function";
  const diag: Record<string, unknown> = {
    attempt,
    hasGetContents,
    sectionCount: Array.isArray(sections) ? sections.length : null,
    innerW: window.innerWidth,
    innerH: window.innerHeight,
    contentsLen: 0,
    hasDoc: false,
    index: null,
    textLen: 0,
    htmlLen: 0,
    childCount: 0,
    firstBlock: null,
    bodyBg: null,
    bodyColor: null,
    htmlScrollW: null,
    htmlScrollH: null,
    iframeRect: null,
    contrast: null,
  };
  if (!hasGetContents) return { diag, doc: null, hasDoc: false, textLen: 0, bad: true };
  let contents: Array<{ doc?: Document | null; index?: number }> = [];
  try {
    contents = renderer!.getContents!() ?? [];
  } catch (error) {
    diag.error = "getContents: " + errorMessage(error);
  }
  const first = contents[0];
  const doc = first?.doc ?? null;
  diag.contentsLen = contents.length;
  diag.index = typeof first?.index === "number" ? first.index : null;
  diag.hasDoc = !!doc;
  if (!doc) return { diag, doc: null, hasDoc: false, textLen: 0, bad: true };
  try {
    const body = doc.body;
    const win = doc.defaultView;
    const textLen = ((body?.innerText ?? body?.textContent ?? "") + "").trim().length;
    const childCount = body?.childElementCount ?? 0;
    let bodyBg: string | null = null;
    let bodyColor: string | null = null;
    if (win && body) {
      const bodyStyle = win.getComputedStyle(body);
      bodyBg = bodyStyle.backgroundColor;
      bodyColor = bodyStyle.color;
    }
    diag.textLen = textLen;
    diag.htmlLen = doc.documentElement?.outerHTML?.length ?? 0;
    diag.childCount = childCount;
    diag.bodyBg = bodyBg;
    diag.bodyColor = bodyColor;
    diag.htmlScrollW = doc.documentElement?.scrollWidth ?? null;
    diag.htmlScrollH = doc.documentElement?.scrollHeight ?? null;
    try {
      const frame = (win?.frameElement ?? null) as Element | null;
      if (frame) {
        const rect = frame.getBoundingClientRect();
        diag.iframeRect = {
          x: Math.round(rect.x),
          y: Math.round(rect.y),
          w: Math.round(rect.width),
          h: Math.round(rect.height),
        };
      }
    } catch {
      // frameElement is null/unreadable if the chapter frame is cross-origin.
    }
    const block = body?.firstElementChild ?? null;
    let bad = false;
    if (block && win) {
      const cs = win.getComputedStyle(block);
      diag.firstBlock = {
        tag: block.tagName.toLowerCase(),
        text: (block.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 80),
        color: cs.color,
        backgroundColor: cs.backgroundColor,
        fontSize: cs.fontSize,
        display: cs.display,
        visibility: cs.visibility,
        opacity: cs.opacity,
      };
      // A publisher-painted block background is what the text actually sits on.
      const blockBg = parseRgba(cs.backgroundColor);
      const bg = effectiveBackground(blockBg && blockBg[3] > 0 ? cs.backgroundColor : bodyBg, theme);
      const ratio = contrastRatio(cs.color, bg);
      diag.contrast = ratio === null ? null : Math.round(ratio * 100) / 100;
      bad =
        cs.display === "none" ||
        cs.visibility === "hidden" ||
        Number(cs.opacity) === 0 ||
        (ratio !== null && ratio < 2.5);
    } else if (win && body) {
      const ratio = contrastRatio(bodyColor, effectiveBackground(bodyBg, theme));
      diag.contrast = ratio === null ? null : Math.round(ratio * 100) / 100;
      bad = ratio !== null && ratio < 2.5;
    }
    return { diag, doc, hasDoc: true, textLen, bad };
  } catch (error) {
    diag.error = "inspect: " + errorMessage(error);
    diag.textLen = 0;
    return { diag, doc, hasDoc: true, textLen: 0, bad: true };
  }
}

/**
 * Last-resort fix when publisher CSS outranks foliate's injected theme styles:
 * add a style element and inline !important declarations on every element
 * (inline !important wins over arbitrary publisher specificity).
 */
function healDocument(doc: Document, theme: string): boolean {
  try {
    const dark = theme === "dark";
    const ink = dark ? THEME_INK.dark : THEME_INK.light;
    const bg = dark ? THEME_BG.dark : THEME_BG.light;
    const link = dark ? THEME_LINK.dark : THEME_LINK.light;
    const root = doc.head ?? doc.documentElement;
    if (!root) return false;
    const style = doc.createElement("style");
    style.setAttribute("data-spectacles-heal", "1");
    style.textContent =
      `html, body { background: ${bg} !important; color: ${ink} !important; } ` +
      `body * { color: ${ink} !important; background-color: transparent !important; } ` +
      `a:link, a:link * { color: ${link} !important; }`;
    root.append(style);
    const elements: Array<Element | null> = [doc.documentElement, doc.body];
    if (doc.body) elements.push(...Array.from(doc.body.querySelectorAll("*")));
    for (const element of elements) {
      if (!element) continue;
      const el = element as HTMLElement;
      if (!el.style) continue;
      const isRoot = el === doc.documentElement || el === doc.body;
      const inLink = typeof el.closest === "function" && el.closest("a") !== null;
      el.style.setProperty("color", inLink && !isRoot ? link : ink, "important");
      if (isRoot) el.style.setProperty("background", bg, "important");
      else el.style.setProperty("background-color", "transparent", "important");
    }
    return true;
  } catch {
    return false;
  }
}

function checkSummary(result: LiveCheck, healed: boolean): string {
  const d = result.diag;
  const parts = [
    `hasDoc=${d.hasDoc === true}`,
    `getContents=${d.hasGetContents === true}`,
    `textLen=${String(d.textLen ?? 0)}`,
    `htmlLen=${String(d.htmlLen ?? 0)}`,
    `childCount=${String(d.childCount ?? 0)}`,
    `index=${String(d.index ?? "?")}`,
    `sections=${String(d.sectionCount ?? "?")}`,
    `contrast=${String(d.contrast ?? "?")}`,
    `healed=${healed}`,
  ];
  if (typeof d.error === "string" && d.error) parts.push(`error=${d.error.slice(0, 80)}`);
  return parts.join(",");
}

async function waitForPaint(ms: number): Promise<void> {
  await new Promise<void>((resolve) => setTimeout(resolve, ms));
  await new Promise<void>((resolve) => {
    // rAF confirms a frame was painted; the timer guards against a throttled/hidden WebView.
    const timer = setTimeout(resolve, 250);
    requestAnimationFrame(() => {
      clearTimeout(timer);
      resolve();
    });
  });
}

/** Verifies the chapter actually painted ink, heals invisible publisher CSS, fails loudly when empty. */
async function liveCheck(view: FoliateView, theme: string): Promise<void> {
  const report = (result: LiveCheck, healed: boolean): string => {
    const summary = checkSummary(result, healed);
    result.diag.healed = healed;
    stage(`check:${summary}`);
    debug(
      { check: summary, ...result.diag },
      result.hasDoc && result.textLen > 0 && !result.bad ? "log" : "error",
    );
    return summary;
  };
  await waitForPaint(700);
  let result = collect(view, theme, 1);
  let summary = report(result, false);
  let attempts = 1;
  while ((!result.hasDoc || result.textLen === 0) && attempts < 3) {
    attempts += 1;
    await waitForPaint(500);
    result = collect(view, theme, attempts);
    summary = report(result, false);
  }
  if (result.hasDoc && result.textLen > 0 && result.bad && result.doc) {
    const healed = healDocument(result.doc, theme);
    if (healed) {
      await waitForPaint(150);
      result = collect(view, theme, attempts + 1);
      summary = report(result, true);
    }
  }
  if (!result.hasDoc || result.textLen === 0) {
    showError(new Error("The chapter loaded but no text was found. " + summary));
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
    await liveCheck(view, theme);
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
