<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import DOMPurify from "dompurify";
  import { marked } from "marked";
  import type {
    PageViewport,
    PDFDocumentLoadingTask,
    PDFDocumentProxy,
    PDFPageProxy,
    RenderTask,
    TextLayer,
  } from "pdfjs-dist";
  import { onDestroy, onMount, tick } from "svelte";
  import { flip } from "svelte/animate";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade, fly } from "svelte/transition";
  import { buildEpubStyles, makeCfiLocator, parseCfi, sanitizeEpubHtml } from "$lib/epub";
  import {
    clipAnnotationQuote,
    escapeTextHtml,
    parseAnnotationLocator,
    resolveTextOffsets,
    type Annotation,
    type TextAnnotationLocator,
  } from "$lib/annotations";
  import { formatAdded, formatBytes, formatFormat, formatName, titleFromPath } from "$lib/format";
  import { canHavePreview, ensurePreview, previews } from "$lib/previews.svelte";
  import {
    DEFAULT_READER_OPTIONS,
    PDF_CSS_UNITS_PER_POINT,
    PDF_ZOOM_MAX,
    PDF_ZOOM_MIN,
    formatPercent,
    makePdfLocator,
    makeScrollLocator,
    parsePdfPage,
    parseReaderOptions,
    parseScrollRatio,
    pdfSpreadPage,
    pdfZoomLabel,
    scrollRatio,
    serializeReaderOptions,
    stepPdfZoom,
    type ReaderOptions,
  } from "$lib/reader";
  import {
    filterBooks,
    formatCounts,
    sortBooks,
    type FormatFilter,
    type LibraryBook,
    type SortMode,
  } from "$lib/library";
  import { isInteractiveTarget, isTouchLayout } from "$lib/platform";

  interface ImportSummary {
    scanned: number;
    imported: number;
    alreadyPresent: number;
  }

  interface ProgressEntry {
    hash: string;
    locator: string;
    percent: number;
    updatedAt: number;
  }

  interface SyncInfo {
    configured: boolean;
    serverUrl: string;
    username: string;
    lastSyncAt: number | null;
    pending: number;
  }

  interface SyncSummary {
    pushed: number;
    pulled: number;
    lastSyncAt: number;
    pending: number;
    booksUploaded: number;
    booksDownloaded: number;
    booksRemoved: number;
  }

  interface FoliateView extends HTMLElement {
    open(source: File): Promise<void>;
    init(options?: {
      lastLocation?: string | { fraction: number };
      showTextStart?: boolean;
    }): Promise<void>;
    prev(): Promise<void>;
    next(): Promise<void>;
    close(): void;
    goTo?(target: string): Promise<unknown>;
    getCFI?(index: number, range: Range): string;
    addAnnotation?(annotation: { value: string }, remove?: boolean): Promise<unknown>;
    deleteAnnotation?(annotation: { value: string }): Promise<unknown>;
    book?: { transformTarget?: EventTarget };
    renderer?: {
      setStyles(styles: string): void;
      setAttribute?(name: string, value: string): void;
      getContents?(): Array<{ doc?: Document; index?: number }>;
    };
  }

  function canRead(format: string): boolean {
    return format === "markdown" || format === "txt" || format === "pdf" || format === "epub";
  }

  type ViewMode = "gallery" | "list";

  interface PendingSelection {
    kind: "text" | "pdf" | "epub";
    locator: string;
    quote: string;
    x: number;
    y: number;
  }

  const FORMAT_ORDER: LibraryBook["format"][] = ["epub", "pdf", "markdown", "txt"];
  const SIDEBAR_KEY = "spectacles.sidebar-collapsed";
  const OVERVIEW_KEY = "spectacles.overview-collapsed";
  const VIEW_KEY = "spectacles.view";
  const READER_OPTIONS_KEY = "spectacles.reader";

  let books = $state<LibraryBook[]>([]);
  let loading = $state(true);
  let importing = $state(false);
  let removing = $state<string | null>(null);
  let confirmRemove = $state<string | null>(null);
  let error = $state<string | null>(null);
  let status = $state<string | null>(null);

  let query = $state("");
  let formatFilter = $state<FormatFilter>("all");
  let sortMode = $state<SortMode>("newest");
  let selectedHash = $state<string | null>(null);
  let sheetBook = $state<LibraryBook | null>(null);
  let sidebarCollapsed = $state(false);
  let overviewCollapsed = $state(false);
  let view = $state<ViewMode>("gallery");

  let progress = $state<Record<string, number>>({});
  let reading = $state<LibraryBook | null>(null);
  let annotations = $state<Annotation[]>([]);
  let notesOpen = $state(false);
  let annotationError = $state<string | null>(null);
  let savingAnnotation = $state(false);
  let pendingSelection = $state<PendingSelection | null>(null);
  let readerText = $state("");
  const plainTextHtml = $derived(escapeTextHtml(readerText));
  let readerHtml = $state("");
  let readerLoading = $state(false);
  let readerError = $state<string | null>(null);
  let readPercent = $state(0);
  let readerEl: HTMLDivElement | undefined = $state();
  let pdfPagedHost: HTMLDivElement | undefined = $state();
  let pdfPagedTextLayers: TextLayer[] = [];
  let pdfBase = { width: 612, height: 792 };
  let pdfScrollHost: HTMLDivElement | undefined = $state();
  let pdfScrollObserver: IntersectionObserver | undefined;
  let pdfScrollShells: HTMLDivElement[] = [];
  let pdfScrollCanvases: HTMLCanvasElement[] = [];
  let pdfScrollRendered: boolean[] = [];
  let pdfScrollBusy: boolean[] = [];
  let pdfScrollSeq = 0;
  let pdfJs: typeof import("pdfjs-dist") | undefined;
  let pdfScrollTextLayers: TextLayer[] = [];
  let pdfPages = $state(0);
  let pdfPage = $state(1);
  let pdfDoc: PDFDocumentProxy | undefined;
  let pdfLoadingTask: PDFDocumentLoadingTask | undefined;
  let pdfRenderTask: RenderTask | undefined;
  let renderSeq = 0;
  let resizeTimer: ReturnType<typeof setTimeout> | undefined;
  let epubHost: HTMLDivElement | undefined = $state();
  let epubView: FoliateView | undefined;
  let lastCfi = "";
  let epubAnnotationTimer: ReturnType<typeof setTimeout> | undefined;
  const epubAppliedAnnotations = new Set<string>();
  let epubBuffer: ArrayBuffer | undefined;
  let epubReloadTimer: ReturnType<typeof setTimeout> | undefined;
  let readerOptions = $state<ReaderOptions>({ ...DEFAULT_READER_OPTIONS });
  let settingsOpen = $state(false);
  let editing = $state(false);
  let draft = $state("");
  let saving = $state(false);
  let editError = $state<string | null>(null);
  let editorEl: HTMLTextAreaElement | undefined = $state();
  let pagedHost: HTMLDivElement | undefined = $state();
  let pagedContent: HTMLDivElement | undefined = $state();
  let textPages = $state(1);
  let textPage = $state(1);

  let syncOpen = $state(false);
  let syncInfo = $state<SyncInfo | null>(null);
  let syncUrl = $state("");
  let syncUsername = $state("");
  let syncPassword = $state("");
  let syncBusy = $state(false);
  let syncError = $state<string | null>(null);
  let syncMessage = $state<string | null>(null);
  let syncInFlight = false;
  let syncDebounce: ReturnType<typeof setTimeout> | undefined;
  let syncInterval: ReturnType<typeof setInterval> | undefined;

  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let scrollFrame = 0;

  async function refresh() {
    books = await invoke<LibraryBook[]>("list_books");
  }

  async function loadProgress() {
    const entries = await invoke<ProgressEntry[]>("list_progress");
    const next: Record<string, number> = {};
    for (const entry of entries) next[entry.hash] = entry.percent;
    progress = next;
  }

  async function refreshSyncInfo() {
    try {
      syncInfo = await invoke<SyncInfo>("sync_status");
    } catch {
      // Keep the previous status; sync is optional.
    }
  }

  async function afterSync(summary: SyncSummary) {
    await refreshSyncInfo();
    await Promise.all([refresh(), loadProgress()]);
    if (reading?.hash) void loadAnnotations(reading.hash);
    if (syncOpen) {
      const parts: string[] = [];
      if (summary.pushed) parts.push(`${summary.pushed} sent`);
      if (summary.pulled) parts.push(`${summary.pulled} received`);
      const bookPart = (count: number, verb: string) =>
        `${count} ${count === 1 ? "book" : "books"} ${verb}`;
      if (summary.booksUploaded) parts.push(bookPart(summary.booksUploaded, "uploaded"));
      if (summary.booksDownloaded) parts.push(bookPart(summary.booksDownloaded, "downloaded"));
      if (summary.booksRemoved) parts.push(`${summary.booksRemoved} removed`);
      if (summary.pending) parts.push(`${summary.pending} waiting`);
      syncMessage = `Synced${parts.length ? ` — ${parts.join(", ")}` : ""}.`;
    }
  }

  async function runSync(manual: boolean): Promise<SyncSummary | null> {
    if (syncInFlight) return null;
    syncInFlight = true;
    if (manual) {
      syncBusy = true;
      syncError = null;
      syncMessage = null;
    }
    try {
      const summary = await invoke<SyncSummary>("sync_now");
      await afterSync(summary);
      return summary;
    } catch (cause) {
      if (manual) syncError = String(cause);
      return null;
    } finally {
      syncInFlight = false;
      if (manual) syncBusy = false;
    }
  }

  function scheduleSync(delay = 1200) {
    if (!syncInfo?.configured) return;
    clearTimeout(syncDebounce);
    syncDebounce = setTimeout(() => {
      if (syncInfo?.configured && !syncInFlight) void runSync(false);
    }, delay);
  }

  function onWindowFocus() {
    if (syncInfo?.configured && !syncInFlight && !syncOpen) void runSync(false);
  }

  async function openSync() {
    syncOpen = true;
    syncError = null;
    syncMessage = null;
    syncPassword = "";
    await refreshSyncInfo();
    if (!syncInfo?.configured && !syncUrl) syncUrl = "http://127.0.0.1:8787";
  }

  function closeSync() {
    syncOpen = false;
    syncPassword = "";
  }

  async function submitSync(mode: "login" | "register") {
    if (syncBusy) return;
    syncBusy = true;
    syncInFlight = true;
    syncError = null;
    syncMessage = null;
    try {
      syncInfo = await invoke<SyncInfo>(mode === "login" ? "sync_login" : "sync_register", {
        serverUrl: syncUrl.trim(),
        username: syncUsername.trim(),
        password: syncPassword,
      });
      syncPassword = "";
      const summary = await invoke<SyncSummary>("sync_now");
      await afterSync(summary);
    } catch (cause) {
      syncError = String(cause);
    } finally {
      syncInFlight = false;
      syncBusy = false;
    }
  }

  async function signOutSync() {
    if (syncBusy) return;
    syncBusy = true;
    syncError = null;
    syncMessage = null;
    try {
      syncInfo = await invoke<SyncInfo>("sync_logout");
      syncMessage = "Signed out — local books, progress and notes are unchanged.";
    } catch (cause) {
      syncError = String(cause);
    } finally {
      syncBusy = false;
    }
  }

  onMount(async () => {
    window.addEventListener("resize", onWindowResize);
    window.addEventListener("focus", onWindowFocus);
    try {
      sidebarCollapsed = localStorage.getItem(SIDEBAR_KEY) === "1";
    } catch {
      // localStorage unavailable; keep the default expanded state
    }
    try {
      overviewCollapsed = localStorage.getItem(OVERVIEW_KEY) === "1";
    } catch {
      // keep the default expanded state
    }
    try {
      readerOptions = parseReaderOptions(localStorage.getItem(READER_OPTIONS_KEY));
    } catch {
      // keep default reader options
    }
    try {
      const storedView = localStorage.getItem(VIEW_KEY);
      if (storedView === "list" || storedView === "gallery") view = storedView;
    } catch {
      // keep the default gallery view
    }
    try {
      await Promise.all([refresh(), loadProgress()]);
    } catch (cause) {
      error = `Could not load the library: ${String(cause)}`;
    } finally {
      loading = false;
    }
    void refreshSyncInfo().then(() => {
      if (syncInfo?.configured) void runSync(false);
    });
    syncInterval = setInterval(() => {
      if (syncInfo?.configured && !syncInFlight && !syncOpen) void runSync(false);
    }, 30_000);
  });

  onDestroy(() => {
    window.removeEventListener("resize", onWindowResize);
    window.removeEventListener("focus", onWindowFocus);
    clearTimeout(statusTimer);
    clearTimeout(saveTimer);
    clearTimeout(resizeTimer);
    clearTimeout(epubReloadTimer);
    clearTimeout(syncDebounce);
    clearInterval(syncInterval);
    cancelAnimationFrame(scrollFrame);
    teardownPdf();
    teardownEpub();
  });

  function persistReaderOptions() {
    try {
      localStorage.setItem(READER_OPTIONS_KEY, serializeReaderOptions(readerOptions));
    } catch {
      // ignore persistence failures
    }
  }

  async function reloadEpub() {
    if (reading?.format !== "epub" || !epubBuffer) return;
    const hash = reading.hash;
    const buffer = epubBuffer.slice(0);
    const saved: ProgressEntry = {
      hash,
      locator: makeCfiLocator(lastCfi, readPercent),
      percent: readPercent,
      updatedAt: 0,
    };
    teardownEpub();
    await openEpub(buffer, saved, hash);
  }

  function scheduleEpubReload() {
    clearTimeout(epubReloadTimer);
    epubReloadTimer = setTimeout(() => {
      void reloadEpub();
    }, 120);
  }

  function setReaderOption(patch: Partial<ReaderOptions>) {
    const previous = readerOptions;
    const next = { ...readerOptions, ...patch };
    if (patch.fontSize !== undefined) {
      next.fontSize = Math.min(160, Math.max(80, Math.round(patch.fontSize / 10) * 10));
    }
    readerOptions = next;
    persistReaderOptions();
    if (reading?.format === "epub") {
      scheduleEpubReload();
    } else if (reading?.format === "pdf") {
      const relayout =
        (patch.mode !== undefined && patch.mode !== previous.mode) ||
        (patch.pdfZoom !== undefined && patch.pdfZoom !== previous.pdfZoom) ||
        (patch.pdfSpread !== undefined && patch.pdfSpread !== previous.pdfSpread);
      if (relayout) void applyPdfMode();
    } else if (reading && (reading.format === "markdown" || reading.format === "txt")) {
      const ratio = readPercent;
      void tick().then(() => {
        if (!reading || (reading.format !== "markdown" && reading.format !== "txt")) return;
        if (readerOptions.mode === "paged") {
          layoutTextPages(1);
          textPageTo(Math.max(1, Math.round(ratio * textPages)), false);
        } else if (readerEl) {
          const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
          readerEl.scrollTop = max * ratio;
        }
      });
    }
  }

  function startEditing() {
    if (!reading || reading.format !== "markdown") return;
    draft = readerText;
    editError = null;
    settingsOpen = false;
    pendingSelection = null;
    notesOpen = false;
    editing = true;
    void tick().then(() => editorEl?.focus());
  }

  function cancelEditing() {
    editing = false;
    draft = "";
    editError = null;
  }

  async function saveEditing() {
    if (!reading || reading.format !== "markdown" || saving) return;
    saving = true;
    editError = null;
    try {
      const oldHash = reading.hash;
      const content = draft;
      const newHash = await invoke<string>("save_book_text", { hash: oldHash, content });
      const size = new Blob([content]).size;
      if (newHash !== oldHash) {
        books = books.map((book) =>
          book.hash === oldHash ? { ...book, hash: newHash, size } : book,
        );
        if (selectedHash === oldHash) selectedHash = newHash;
        if (oldHash in progress) {
          progress[newHash] = progress[oldHash];
          delete progress[oldHash];
        }
      }
      reading = { ...reading, hash: newHash, size };
      readerText = content;
      if (newHash !== oldHash) {
        void loadAnnotations(newHash);
        scheduleSync(1000);
      }
      const rendered = marked.parse(content, { async: false, gfm: true });
      readerHtml = DOMPurify.sanitize(String(rendered));
      editing = false;
      draft = "";
      await tick();
      if (readerOptions.mode === "paged") {
        const ratio = readPercent;
        layoutTextPages(1);
        textPageTo(Math.max(1, Math.round(ratio * textPages)), false);
        await persistProgress(newHash, readPercent, makePdfLocator(textPage, textPages || 1));
      } else {
        if (readerEl) {
          const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
          readerEl.scrollTop = max * readPercent;
        }
        await persistProgress(newHash, readPercent, makeScrollLocator(readPercent));
      }
    } catch (cause) {
      editError = `Could not save: ${String(cause)}`;
    } finally {
      saving = false;
    }
  }

  function onEditorKeydown(event: KeyboardEvent) {
    if (event.key !== "Tab" || !editorEl) return;
    event.preventDefault();
    const start = editorEl.selectionStart;
    const end = editorEl.selectionEnd;
    draft = `${draft.slice(0, start)}  ${draft.slice(end)}`;
    void tick().then(() => {
      if (!editorEl) return;
      editorEl.selectionStart = editorEl.selectionEnd = start + 2;
    });
  }

  let selectionFrame = 0;

  async function loadAnnotations(hash: string) {
    try {
      const list = await invoke<Annotation[]>("list_annotations", { hash });
      if (reading?.hash === hash) annotations = list;
    } catch (cause) {
      if (reading?.hash === hash) annotationError = `Could not load annotations: ${String(cause)}`;
    }
  }

  function selectionOwner(node: Node): Element | null {
    return node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement;
  }

  function textContainerForRange(range: Range): HTMLElement | null {
    const container = selectionOwner(range.startContainer)?.closest<HTMLElement>(".prose");
    if (!container || container.closest(".editor-wrap")) return null;
    if (!container.contains(range.endContainer)) return null;
    return container;
  }

  function rangeOffsetsIn(container: HTMLElement, range: Range): { start: number; end: number } | null {
    const probe = document.createRange();
    probe.selectNodeContents(container);
    probe.setEnd(range.startContainer, range.startOffset);
    const start = probe.toString().length;
    probe.setEnd(range.endContainer, range.endOffset);
    const end = probe.toString().length;
    return end > start ? { start, end } : null;
  }

  function scheduleSelectionProbe() {
    cancelAnimationFrame(selectionFrame);
    selectionFrame = requestAnimationFrame(() => {
      if (!reading || editing) {
        pendingSelection = null;
        return;
      }
      if (reading.format === "pdf") {
        probePdfSelection();
        return;
      }
      if (reading.format === "epub") return;
      if (reading.format !== "markdown" && reading.format !== "txt") {
        pendingSelection = null;
        return;
      }
      const selection = window.getSelection();
      if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
        pendingSelection = null;
        return;
      }
      const range = selection.getRangeAt(0);
      const container = textContainerForRange(range);
      if (!container) {
        pendingSelection = null;
        return;
      }
      const rawQuote = selection.toString();
      const offsets = rangeOffsetsIn(container, range);
      if (!rawQuote.trim() || !offsets) {
        pendingSelection = null;
        return;
      }
      const fullText = container.textContent ?? "";
      const total = fullText.length || 1;
      const percent = Math.min(1, Math.max(0, offsets.start / total));
      const box = range.getBoundingClientRect();
      const x = Math.min(window.innerWidth - 84, Math.max(84, box.left + box.width / 2));
      let y = box.top - 28;
      if (y < 30) y = box.bottom + 28;
      y = Math.min(window.innerHeight - 26, Math.max(26, y));
      pendingSelection = {
        kind: "text",
        quote: clipAnnotationQuote(rawQuote),
        locator: JSON.stringify({
          kind: "text",
          start: offsets.start,
          end: offsets.end,
          percent,
          prefix: fullText.slice(Math.max(0, offsets.start - 32), offsets.start),
          suffix: fullText.slice(offsets.end, offsets.end + 32),
        }),
        x,
        y,
      };
    });
  }

  function round4(value: number): number {
    return Math.round(value * 10_000) / 10_000;
  }

  function probePdfSelection() {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
      pendingSelection = null;
      return;
    }
    const range = selection.getRangeAt(0);
    const textLayer = selectionOwner(range.startContainer)?.closest<HTMLElement>(".textLayer");
    if (!textLayer || !textLayer.contains(range.endContainer)) {
      pendingSelection = null;
      return;
    }
    const host = textLayer.closest<HTMLElement>("[data-pdf-page]");
    const page = host ? Number(host.dataset.pdfPage) : Number.NaN;
    const rawQuote = selection.toString();
    const box = textLayer.getBoundingClientRect();
    if (
      !host ||
      !Number.isInteger(page) ||
      page < 1 ||
      !rawQuote.trim() ||
      box.width <= 0 ||
      box.height <= 0
    ) {
      pendingSelection = null;
      return;
    }
    const rects: Array<{ x: number; y: number; w: number; h: number }> = [];
    for (const rect of Array.from(range.getClientRects())) {
      const left = Math.max(rect.left, box.left);
      const top = Math.max(rect.top, box.top);
      const right = Math.min(rect.right, box.right);
      const bottom = Math.min(rect.bottom, box.bottom);
      const width = right - left;
      const height = bottom - top;
      if (width < 0.5 || height < 0.5) continue;
      const x = Math.min(1, Math.max(0, (left - box.left) / box.width));
      const y = Math.min(1, Math.max(0, (top - box.top) / box.height));
      const w = Math.min(1 - x, width / box.width);
      const h = Math.min(1 - y, height / box.height);
      if (w <= 0 || h <= 0) continue;
      rects.push({ x: round4(x), y: round4(y), w: round4(w), h: round4(h) });
      if (rects.length >= 200) break;
    }
    if (rects.length === 0) {
      pendingSelection = null;
      return;
    }
    const rangeBox = range.getBoundingClientRect();
    const x = Math.min(window.innerWidth - 84, Math.max(84, rangeBox.left + rangeBox.width / 2));
    let y = rangeBox.top - 28;
    if (y < 30) y = rangeBox.bottom + 28;
    y = Math.min(window.innerHeight - 26, Math.max(26, y));
    pendingSelection = {
      kind: "pdf",
      quote: clipAnnotationQuote(rawQuote),
      locator: JSON.stringify({
        kind: "pdf",
        page,
        rects,
        percent: pdfPages > 0 ? page / pdfPages : 0,
      }),
      x,
      y,
    };
  }

  function clearSelectionEverywhere() {
    window.getSelection()?.removeAllRanges();
    for (const content of epubView?.renderer?.getContents?.() ?? []) {
      content.doc?.getSelection()?.removeAllRanges();
    }
  }

  function onWindowMouseDown(event: MouseEvent) {
    if (!pendingSelection || reading?.format !== "epub") return;
    const target = event.target as Element | null;
    if (target?.closest?.(".selection-toolbar")) return;
    pendingSelection = null;
  }

  function probeEpubSelection(view: FoliateView, doc: Document, index: number, hash: string) {
    if (reading?.hash !== hash || reading.format !== "epub" || editing) return;
    const selection = doc.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
      if (pendingSelection?.kind === "epub") pendingSelection = null;
      return;
    }
    const range = selection.getRangeAt(0);
    const rawQuote = selection.toString();
    if (!rawQuote.trim()) {
      if (pendingSelection?.kind === "epub") pendingSelection = null;
      return;
    }
    let cfi = "";
    try {
      cfi = view.getCFI?.(index, range) ?? "";
    } catch {
      cfi = "";
    }
    if (!cfi) {
      pendingSelection = null;
      return;
    }
    const frameRect = doc.defaultView?.frameElement?.getBoundingClientRect();
    const readerRect = readerEl?.getBoundingClientRect();
    const offsetLeft = frameRect?.left ?? readerRect?.left ?? 0;
    const offsetTop = frameRect?.top ?? readerRect?.top ?? 0;
    const rangeRect = range.getBoundingClientRect();
    const x = Math.min(
      window.innerWidth - 84,
      Math.max(84, offsetLeft + rangeRect.left + rangeRect.width / 2),
    );
    let y = offsetTop + rangeRect.top - 28;
    if (y < 30) y = offsetTop + rangeRect.bottom + 28;
    y = Math.min(window.innerHeight - 26, Math.max(26, y));
    pendingSelection = {
      kind: "epub",
      quote: clipAnnotationQuote(rawQuote),
      locator: JSON.stringify({ kind: "epub", cfi, fraction: readPercent }),
      x,
      y,
    };
  }

  function attachEpubSelection(view: FoliateView, doc: Document, index: number, hash: string) {
    const check = () => probeEpubSelection(view, doc, index, hash);
    doc.addEventListener("pointerup", check);
    doc.addEventListener("keyup", check);
  }

  function scheduleEpubAnnotationSync() {
    clearTimeout(epubAnnotationTimer);
    epubAnnotationTimer = setTimeout(() => void syncEpubAnnotations(), 60);
  }

  async function syncEpubAnnotations() {
    const view = epubView;
    const book = reading;
    if (!view || !book || book.format !== "epub") return;
    if (typeof view.addAnnotation !== "function") return;
    const wanted = new Set<string>();
    for (const annotation of annotations) {
      const locator = parseAnnotationLocator(annotation.locator);
      if (locator?.kind === "epub") wanted.add(locator.cfi);
    }
    for (const cfi of [...epubAppliedAnnotations]) {
      if (wanted.has(cfi)) continue;
      epubAppliedAnnotations.delete(cfi);
      try {
        await view.deleteAnnotation?.({ value: cfi });
      } catch {
        // section not loaded
      }
    }
    for (const cfi of wanted) {
      if (reading?.hash !== book.hash) return;
      epubAppliedAnnotations.add(cfi);
      try {
        await view.addAnnotation?.({ value: cfi });
      } catch {
        // section not loaded yet; retried when the section loads
      }
    }
  }

  function paintPdfAnnotationLayer(host: HTMLElement, page: number) {
    let layer = host.querySelector<HTMLDivElement>(":scope > .annotation-layer");
    if (!layer) {
      layer = document.createElement("div");
      layer.className = "annotation-layer";
      host.append(layer);
    }
    layer.replaceChildren();
    for (const annotation of annotations) {
      const locator = parseAnnotationLocator(annotation.locator);
      if (!locator || locator.kind !== "pdf" || locator.page !== page) continue;
      for (const rect of locator.rects) {
        const mark = document.createElement("span");
        mark.className = "pdf-annotation-mark";
        mark.dataset.annotationId = String(annotation.id);
        mark.style.left = `${rect.x * 100}%`;
        mark.style.top = `${rect.y * 100}%`;
        mark.style.width = `${rect.w * 100}%`;
        mark.style.height = `${rect.h * 100}%`;
        layer.append(mark);
      }
    }
    layer.hidden = layer.childElementCount === 0;
  }

  function refreshPdfAnnotationLayers() {
    if (!readerEl) return;
    for (const host of readerEl.querySelectorAll<HTMLElement>("[data-pdf-page]")) {
      const page = Number(host.dataset.pdfPage);
      if (Number.isInteger(page) && page > 0) paintPdfAnnotationLayer(host, page);
    }
  }

  async function createAnnotation(openNote: boolean) {
    const pending = pendingSelection;
    const book = reading;
    if (!pending || !book || savingAnnotation) return;
    savingAnnotation = true;
    annotationError = null;
    try {
      const created = await invoke<Annotation>("add_annotation", {
        hash: book.hash,
        locator: pending.locator,
        quote: pending.quote,
        note: "",
      });
      if (reading?.hash === book.hash) {
        annotations = [...annotations, created];
        if (openNote) {
          notesOpen = true;
          void tick().then(() => {
            const input = document.querySelector<HTMLTextAreaElement>(
              `.notes-panel textarea[data-note-id="${created.id}"]`,
            );
            input?.focus();
          });
        }
      }
      pendingSelection = null;
      clearSelectionEverywhere();
      scheduleSync(800);
    } catch (cause) {
      annotationError = `Could not save highlight: ${String(cause)}`;
    } finally {
      savingAnnotation = false;
    }
  }

  async function saveAnnotationNote(annotation: Annotation, value: string) {
    if (value === annotation.note) return;
    try {
      const updated = await invoke<Annotation | null>("update_annotation", {
        id: annotation.id,
        note: value,
      });
      if (updated) {
        annotations = annotations.map((item) => (item.id === updated.id ? updated : item));
        scheduleSync(800);
      }
    } catch (cause) {
      annotationError = `Could not save note: ${String(cause)}`;
    }
  }

  async function deleteAnnotation(annotation: Annotation) {
    try {
      await invoke<boolean>("delete_annotation", { id: annotation.id });
      annotations = annotations.filter((item) => item.id !== annotation.id);
      scheduleSync(800);
    } catch (cause) {
      annotationError = `Could not delete highlight: ${String(cause)}`;
    }
  }

  async function jumpToAnnotation(annotation: Annotation) {
    const locator = parseAnnotationLocator(annotation.locator);
    if (!locator || !reading) return;
    if (locator.kind === "text") {
      if (
        readerOptions.mode === "paged" &&
        (reading.format === "markdown" || reading.format === "txt")
      ) {
        const page = Math.min(textPages, Math.max(1, Math.floor(locator.percent * textPages) + 1));
        textPageTo(page);
      } else if (readerEl) {
        const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
        readerEl.scrollTo({
          top: max * locator.percent,
          behavior: prefersReducedMotion.current ? "auto" : "smooth",
        });
      }
      return;
    }
    if (locator.kind === "pdf") {
      if (readerOptions.mode === "scroll") {
        scrollToPdfPage(locator.page, prefersReducedMotion.current ? "auto" : "smooth");
      } else {
        await goToPdfPage(locator.page);
      }
      return;
    }
    if (locator.kind === "epub" && epubView?.goTo) {
      await epubView.goTo(locator.cfi);
    }
  }

  function clearAnnotationMarks(container: HTMLElement) {
    for (const mark of container.querySelectorAll("mark.annotation-mark-text")) {
      const parent = mark.parentNode;
      if (!parent) continue;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      parent.removeChild(mark);
    }
    // Do not call normalize() here: the container is Svelte-managed and empty text
    // anchors created by {@html} / {#if} must survive.
  }

  function wrapTextRange(container: HTMLElement, start: number, end: number, id: string) {
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
    const segments: Array<{ node: Text; from: number; to: number }> = [];
    let offset = 0;
    let current = walker.nextNode();
    while (current) {
      const text = current as Text;
      const length = text.data.length;
      const nodeStart = offset;
      offset += length;
      if (offset > start && nodeStart < end) {
        const from = Math.max(0, start - nodeStart);
        const to = Math.min(length, end - nodeStart);
        if (to > from) segments.push({ node: text, from, to });
      }
      current = walker.nextNode();
    }
    for (const segment of segments) {
      let target = segment.node;
      if (segment.from > 0) target = target.splitText(segment.from);
      if (segment.to - segment.from < target.data.length) {
        target.splitText(segment.to - segment.from);
      }
      const mark = document.createElement("mark");
      mark.className = "annotation-mark-text";
      mark.dataset.annotationId = String(id);
      target.parentNode?.insertBefore(mark, target);
      mark.append(target);
    }
  }

  function applyTextAnnotationMarks() {
    if (reading?.format !== "markdown" && reading?.format !== "txt") return;
    if (editing) return;
    const container = readerEl?.querySelector<HTMLElement>(".prose");
    if (!container) return;
    clearAnnotationMarks(container);
    if (annotations.length === 0) return;
    const fullText = container.textContent ?? "";
    const items = annotations
      .map((annotation) => ({
        annotation,
        locator: parseAnnotationLocator(annotation.locator),
      }))
      .filter(
        (entry): entry is { annotation: Annotation; locator: TextAnnotationLocator } =>
          entry.locator?.kind === "text",
      )
      .sort((a, b) => a.locator.start - b.locator.start);
    for (const { annotation, locator } of items) {
      const resolved = resolveTextOffsets(fullText, annotation.quote, locator);
      if (!resolved) continue;
      wrapTextRange(container, resolved.start, resolved.end, annotation.id);
    }
  }

  function layoutTextPages(targetPage?: number) {
    const host = pagedHost;
    const content = pagedContent;
    if (!host || !content) return;
    const width = Math.max(200, host.clientWidth);
    const height = Math.max(160, host.clientHeight);
    const gap = 48;
    content.style.transition = "none";
    content.style.transform = "translateX(0px)";
    content.style.height = `${height}px`;
    content.style.width = `${width}px`;
    content.style.columnWidth = `${width}px`;
    content.style.columnGap = `${gap}px`;
    const total = Math.max(1, Math.round((content.scrollWidth + gap) / (width + gap)));
    textPages = total;
    const page = Math.min(total, Math.max(1, Math.round(targetPage ?? textPage)));
    textPage = page;
    content.style.transform = `translateX(${-(page - 1) * (width + gap)}px)`;
    readPercent = total > 0 ? page / total : 0;
  }

  function textPageTo(page: number, smooth = true) {
    const host = pagedHost;
    const content = pagedContent;
    if (!host || !content) return;
    const width = Math.max(200, host.clientWidth);
    const gap = 48;
    const total = Math.max(1, textPages);
    const next = Math.min(total, Math.max(1, Math.round(page)));
    textPage = next;
    content.style.transition =
      smooth && !prefersReducedMotion.current
        ? "transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1)"
        : "none";
    content.style.transform = `translateX(${-(next - 1) * (width + gap)}px)`;
    readPercent = next / total;
    if (reading) {
      scheduleSave(reading.hash, readPercent, makePdfLocator(next, total));
    }
  }

  function textStep(delta: number) {
    if (!reading || (reading.format !== "markdown" && reading.format !== "txt")) return;
    if (readerOptions.mode !== "paged") return;
    textPageTo(textPage + delta);
  }

  async function persistProgress(hash: string, percent: number, locator: string) {
    progress[hash] = percent;
    try {
      await invoke("save_progress", { hash, locator, percent });
      scheduleSync(2000);
    } catch {
      // Best effort; the next scroll or close retries.
    }
  }

  function scheduleSave(hash: string, percent: number, locator: string) {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      void persistProgress(hash, percent, locator);
    }, 400);
  }

  function currentLocator(): string {
    if (!reading) return "{}";
    if (reading.format === "pdf") return makePdfLocator(pdfPage, pdfPages || 1);
    if (reading.format === "epub") return makeCfiLocator(lastCfi, readPercent);
    if (readerOptions.mode === "paged") return makePdfLocator(textPage, textPages || 1);
    return makeScrollLocator(readPercent);
  }

  function teardownEpub() {
    if (epubView) {
      try {
        epubView.close();
      } catch {
        // element already detached
      }
      epubView.remove();
      epubView = undefined;
    }
    clearTimeout(epubAnnotationTimer);
    epubAppliedAnnotations.clear();
    lastCfi = "";
  }

  const PDF_SPREAD_GAP = 16;

  function pdfLayoutBox(): { width: number; height: number } {
    if (!readerEl) return { width: 760, height: 800 };
    const styles = getComputedStyle(readerEl);
    const padX = parseFloat(styles.paddingLeft) + parseFloat(styles.paddingRight);
    const padY = parseFloat(styles.paddingTop) + parseFloat(styles.paddingBottom);
    return {
      width: Math.max(240, readerEl.clientWidth - padX),
      height: Math.max(200, readerEl.clientHeight - padY),
    };
  }

  function pdfScaleFor(
    base: { width: number; height: number },
    perPageWidth: number,
    availableHeight: number,
  ): number {
    const zoom = readerOptions.pdfZoom;
    if (zoom === "fit-width") {
      return Math.max(240, Math.min(perPageWidth, 920)) / base.width;
    }
    if (zoom === "fit-page") {
      return Math.min(
        Math.max(240, Math.min(perPageWidth, 920)) / base.width,
        Math.max(200, availableHeight) / base.height,
      );
    }
    return (zoom / 100) * PDF_CSS_UNITS_PER_POINT;
  }

  function pdfRenderDpr(cssViewport: PageViewport): number {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const pixels = cssViewport.width * cssViewport.height * dpr * dpr;
    const budget = 24_000_000;
    if (pixels <= budget) return dpr;
    return Math.max(1, Math.sqrt(budget / (cssViewport.width * cssViewport.height)));
  }

  function pdfCurrentSpread(): 1 | 2 {
    return readerOptions.mode === "paged" && readerOptions.pdfSpread === 2 ? 2 : 1;
  }

  function pdfShownCount(): number {
    if (pdfCurrentSpread() !== 2) return 1;
    return pdfPage + 1 <= pdfPages ? 2 : 1;
  }

  function pdfAtEnd(): boolean {
    return pdfPages === 0 || pdfPage + pdfShownCount() - 1 >= pdfPages;
  }

  function currentPdfZoomPercent(): number {
    const box = pdfLayoutBox();
    const perPageWidth =
      pdfCurrentSpread() === 2 ? (box.width - PDF_SPREAD_GAP) / 2 : box.width;
    const scale = pdfScaleFor(pdfBase, perPageWidth, box.height);
    return Math.round((scale / PDF_CSS_UNITS_PER_POINT) * 100);
  }

  function pdfStepZoom(direction: 1 | -1) {
    if (reading?.format !== "pdf") return;
    const next = stepPdfZoom(readerOptions.pdfZoom, currentPdfZoomPercent(), direction);
    if (next !== readerOptions.pdfZoom) setReaderOption({ pdfZoom: next });
  }

  function teardownPdfPaged() {
    renderSeq += 1;
    pdfRenderTask?.cancel();
    pdfRenderTask = undefined;
    for (const layer of pdfPagedTextLayers) layer.cancel();
    pdfPagedTextLayers = [];
    pdfPagedHost?.replaceChildren();
  }

  function teardownPdf() {
    teardownPdfScroll();
    teardownPdfPaged();
    if (pdfLoadingTask) {
      void pdfLoadingTask.destroy();
      pdfLoadingTask = undefined;
    }
    pdfDoc = undefined;
    pdfPages = 0;
    pdfPage = 1;
  }

  async function renderPdfPage() {
    const doc = pdfDoc;
    const host = pdfPagedHost;
    if (!doc || !host) return;
    const sequence = ++renderSeq;
    pdfRenderTask?.cancel();
    pdfRenderTask = undefined;
    for (const layer of pdfPagedTextLayers) layer.cancel();
    pdfPagedTextLayers = [];
    host.replaceChildren();
    const numbers = [pdfPage];
    if (pdfCurrentSpread() === 2 && pdfPage + 1 <= pdfPages) numbers.push(pdfPage + 1);
    const box = pdfLayoutBox();
    const perPageWidth =
      numbers.length > 1 ? (box.width - PDF_SPREAD_GAP) / 2 : box.width;
    for (const number of numbers) {
      const page = await doc.getPage(number);
      if (sequence !== renderSeq) return;
      const base = page.getViewport({ scale: 1 });
      pdfBase = { width: base.width, height: base.height };
      const scale = pdfScaleFor(base, perPageWidth, box.height);
      const cssViewport = page.getViewport({ scale });
      const dpr = pdfRenderDpr(cssViewport);
      const viewport = page.getViewport({ scale: scale * dpr });
      const wrap = document.createElement("div");
      wrap.className = "pdf-page";
      wrap.dataset.pdfPage = String(number);
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.floor(viewport.width));
      canvas.height = Math.max(1, Math.floor(viewport.height));
      canvas.style.width = `${Math.floor(cssViewport.width)}px`;
      canvas.style.height = `${Math.floor(cssViewport.height)}px`;
      const textHost = document.createElement("div");
      textHost.className = "textLayer";
      textHost.style.width = `${Math.floor(cssViewport.width)}px`;
      textHost.style.height = `${Math.floor(cssViewport.height)}px`;
      wrap.append(canvas, textHost);
      host.append(wrap);
      paintPdfAnnotationLayer(wrap, number);
      const task = page.render({ canvas, viewport });
      pdfRenderTask = task;
      try {
        await task.promise;
      } catch (error) {
        if ((error as { name?: string })?.name !== "RenderingCancelledException") throw error;
      }
      if (sequence !== renderSeq) return;
      const layer = await renderPdfTextLayer(page, cssViewport, textHost);
      if (sequence !== renderSeq) {
        layer?.cancel();
        return;
      }
      if (layer) pdfPagedTextLayers.push(layer);
    }
  }

  function teardownPdfScroll() {
    pdfScrollSeq += 1;
    for (const layer of pdfScrollTextLayers) layer.cancel();
    pdfScrollTextLayers = [];
    pdfScrollObserver?.disconnect();
    pdfScrollObserver = undefined;
    pdfScrollShells = [];
    pdfScrollCanvases = [];
    pdfScrollRendered = [];
    pdfScrollBusy = [];
    if (pdfScrollHost) pdfScrollHost.replaceChildren();
  }

  async function renderPdfTextLayer(
    page: PDFPageProxy,
    viewport: PageViewport,
    host: HTMLElement,
  ): Promise<TextLayer | undefined> {
    const library = pdfJs;
    if (!library) return undefined;
    host.style.setProperty("--scale-factor", String(viewport.scale));
    host.style.setProperty("--user-unit", "1");
    host.style.setProperty("--total-scale-factor", String(viewport.scale));
    host.style.setProperty("--scale-round-x", "1px");
    host.style.setProperty("--scale-round-y", "1px");
    const layer = new library.TextLayer({
      textContentSource: page.streamTextContent({ includeMarkedContent: true }),
      container: host,
      viewport,
    });
    try {
      await layer.render();
    } catch {
      // layer cancelled because the page changed
    }
    return layer;
  }

  async function renderPdfScrollPage(index: number) {
    const doc = pdfDoc;
    const seq = pdfScrollSeq;
    const host = pdfScrollHost;
    const canvas = pdfScrollCanvases[index];
    const shell = pdfScrollShells[index];
    if (!doc || !host || !canvas || !shell || pdfScrollRendered[index] || pdfScrollBusy[index]) {
      return;
    }
    pdfScrollBusy[index] = true;
    try {
      const page = await doc.getPage(index + 1);
      if (seq !== pdfScrollSeq || !pdfScrollHost) return;
      const base = page.getViewport({ scale: 1 });
      pdfBase = { width: base.width, height: base.height };
      const box = pdfLayoutBox();
      const scale = pdfScaleFor(base, box.width, box.height);
      const cssViewport = page.getViewport({ scale });
      const dpr = pdfRenderDpr(cssViewport);
      const viewport = page.getViewport({ scale: scale * dpr });
      shell.style.aspectRatio = `${base.width} / ${base.height}`;
      shell.style.width = `${Math.floor(cssViewport.width)}px`;
      shell.style.height = `${Math.floor(cssViewport.height)}px`;
      canvas.width = Math.max(1, Math.floor(viewport.width));
      canvas.height = Math.max(1, Math.floor(viewport.height));
      canvas.style.width = "100%";
      canvas.style.height = "100%";
      const task = page.render({ canvas, viewport });
      await task.promise;
      if (seq !== pdfScrollSeq) return;
      pdfScrollRendered[index] = true;
      let textHost = shell.querySelector<HTMLElement>(":scope > .textLayer");
      if (!textHost) {
        textHost = document.createElement("div");
        textHost.className = "textLayer";
        textHost.style.width = `${Math.floor(cssViewport.width)}px`;
        textHost.style.height = `${Math.floor(cssViewport.height)}px`;
        shell.append(textHost);
      }
      const layer = await renderPdfTextLayer(page, cssViewport, textHost);
      if (layer && seq === pdfScrollSeq) pdfScrollTextLayers.push(layer);
    } catch (error) {
      if ((error as { name?: string })?.name !== "RenderingCancelledException") {
        // Leave the placeholder; the observer retries when it re-enters the viewport.
      }
    } finally {
      pdfScrollBusy[index] = false;
    }
  }

  function pdfPageFromScroll(): number {
    if (!readerEl || pdfScrollShells.length === 0) return pdfPage;
    const marker = readerEl.getBoundingClientRect().top + readerEl.clientHeight * 0.35;
    let page = 1;
    for (let index = 0; index < pdfScrollShells.length; index += 1) {
      if (pdfScrollShells[index].getBoundingClientRect().top <= marker) page = index + 1;
      else break;
    }
    return page;
  }

  function scrollToPdfPage(page: number, behavior: ScrollBehavior = "auto") {
    if (!readerEl) return;
    const shell = pdfScrollShells[Math.min(pdfScrollShells.length, Math.max(1, page)) - 1];
    if (!shell) return;
    const top =
      shell.getBoundingClientRect().top -
      readerEl.getBoundingClientRect().top +
      readerEl.scrollTop -
      12;
    readerEl.scrollTo({ top: Math.max(0, top), behavior });
  }

  async function setupPdfScroll(startPage: number) {
    teardownPdfScroll();
    const doc = pdfDoc;
    const host = pdfScrollHost;
    if (!doc || !host || !readerEl) return;
    const seq = ++pdfScrollSeq;
    const total = doc.numPages;
    let aspect = 1.414;
    let initialWidth = 600;
    try {
      const first = await doc.getPage(1);
      const base = first.getViewport({ scale: 1 });
      aspect = base.height / base.width;
      const box = pdfLayoutBox();
      initialWidth = Math.floor(base.width * pdfScaleFor(base, box.width, box.height));
    } catch {
      // keep a default portrait ratio
    }
    if (seq !== pdfScrollSeq || !pdfScrollHost || !readerEl) return;
    for (let index = 0; index < total; index += 1) {
      const shell = document.createElement("div");
      shell.className = "pdf-page-shell";
      shell.style.aspectRatio = `1 / ${aspect}`;
      shell.style.width = `${initialWidth}px`;
      shell.dataset.index = String(index);
      shell.dataset.pdfPage = String(index + 1);
      const canvas = document.createElement("canvas");
      shell.append(canvas);
      host.append(shell);
      paintPdfAnnotationLayer(shell, index + 1);
      pdfScrollShells.push(shell);
      pdfScrollCanvases.push(canvas);
      pdfScrollRendered.push(false);
      pdfScrollBusy.push(false);
    }
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const index = Number((entry.target as HTMLElement).dataset.index);
          if (Number.isInteger(index)) void renderPdfScrollPage(index);
        }
      },
      { root: readerEl, rootMargin: "900px 0px" },
    );
    pdfScrollObserver = observer;
    for (const shell of pdfScrollShells) observer.observe(shell);
    const page = Math.min(total, Math.max(1, Math.round(startPage)));
    pdfPage = page;
    readPercent = total > 0 ? page / total : 0;
    await tick();
    scrollToPdfPage(page, "auto");
  }

  async function applyPdfMode() {
    if (reading?.format !== "pdf" || !pdfDoc) return;
    const page = pdfPage;
    if (readerOptions.mode === "scroll") {
      teardownPdfPaged();
      await tick();
      if (reading?.format !== "pdf" || !pdfScrollHost) return;
      await setupPdfScroll(page);
    } else {
      teardownPdfScroll();
      await tick();
      if (reading?.format !== "pdf" || !pdfPagedHost) return;
      pdfPage = pdfSpreadPage(page, pdfPages, readerOptions.pdfSpread);
      readPercent = pdfPages > 0 ? pdfPage / pdfPages : 0;
      await renderPdfPage();
    }
  }

  async function openPdf(bytes: Uint8Array, saved: ProgressEntry | null, hash: string) {
    const pdfjs = await import("pdfjs-dist");
    const worker = await import("pdfjs-dist/build/pdf.worker.min.mjs?url");
    pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
    const loadingTask = pdfjs.getDocument({ data: bytes });
    const doc = await loadingTask.promise;
    if (reading?.hash !== hash) {
      void loadingTask.destroy();
      return;
    }
    pdfJs = pdfjs;
    pdfLoadingTask = loadingTask;
    pdfDoc = doc;
    pdfPages = doc.numPages;
    const page = saved ? parsePdfPage(saved.locator, saved.percent, doc.numPages) : 1;
    pdfPage = pdfSpreadPage(page, doc.numPages, pdfCurrentSpread());
    readPercent = doc.numPages > 0 ? pdfPage / doc.numPages : 0;
    await tick();
    if (readerOptions.mode === "scroll") await setupPdfScroll(pdfPage);
    else await renderPdfPage();
  }

  async function goToPdfPage(target: number) {
    if (!pdfDoc || pdfPages === 0) return;
    const next = pdfSpreadPage(target, pdfPages, pdfCurrentSpread());
    if (next === pdfPage) return;
    pdfPage = next;
    readPercent = next / pdfPages;
    await tick();
    await renderPdfPage();
    if (reading?.format === "pdf") {
      scheduleSave(reading.hash, readPercent, makePdfLocator(pdfPage, pdfPages));
    }
  }

  function pdfStep(delta: number) {
    if (readerOptions.mode === "scroll") {
      const next = Math.min(pdfPages || 1, Math.max(1, pdfPage + delta));
      if (next === pdfPage) return;
      scrollToPdfPage(next, prefersReducedMotion.current ? "auto" : "smooth");
    } else {
      void goToPdfPage(pdfPage + delta * pdfCurrentSpread());
    }
  }

  function onWindowResize() {
    if (!reading) return;
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      if (!reading) return;
      if (reading.format === "pdf") {
        if (readerOptions.mode === "scroll") void setupPdfScroll(pdfPage);
        else void renderPdfPage();
      } else if (
        (reading.format === "markdown" || reading.format === "txt") &&
        readerOptions.mode === "paged" &&
        !editing
      ) {
        const ratio = readPercent;
        layoutTextPages(1);
        textPageTo(Math.max(1, Math.round(ratio * textPages)), false);
      }
    }, 140);
  }

  async function openEpub(buffer: ArrayBuffer, saved: ProgressEntry | null, hash: string) {
    await import("$lib/foliate-js/view.js");
    if (reading?.hash !== hash) return;
    epubBuffer = buffer;
    await tick();
    if (!epubHost || reading?.hash !== hash) return;
    teardownEpub();
    const view = document.createElement("foliate-view") as FoliateView;
    view.style.display = "block";
    view.style.width = "100%";
    view.style.height = "100%";
    epubView = view;
    epubHost.append(view);
    const file = new File([buffer], `${titleFromPath(reading.path)}.epub`, {
      type: "application/epub+zip",
    });
    await view.open(file);
    if (reading?.hash !== hash) {
      teardownEpub();
      return;
    }
    view.book?.transformTarget?.addEventListener("data", (event) => {
      const detail = (event as CustomEvent).detail as { type?: unknown; data?: unknown };
      if (detail && typeof detail.type === "string" && /html/i.test(detail.type)) {
        detail.data = Promise.resolve(detail.data).then((data: unknown) =>
          typeof data === "string" ? sanitizeEpubHtml(data) : data,
        );
      }
    });
    view.addEventListener("relocate", (event) => {
      if (reading?.hash !== hash) return;
      const detail = (event as CustomEvent).detail as { cfi?: string; fraction?: number };
      const fraction =
        typeof detail.fraction === "number" && Number.isFinite(detail.fraction)
          ? Math.min(1, Math.max(0, detail.fraction))
          : readPercent;
      readPercent = fraction;
      if (typeof detail.cfi === "string" && detail.cfi.length > 0) lastCfi = detail.cfi;
      scheduleSave(hash, fraction, makeCfiLocator(lastCfi, fraction));
    });
    const overlayerModule = await import("$lib/foliate-js/overlayer.js");
    if (reading?.hash !== hash) {
      teardownEpub();
      return;
    }
    view.addEventListener("draw-annotation", (event) => {
      const detail = (event as CustomEvent).detail as {
        draw?: (drawer: (rects: DOMRectList) => Element, options?: unknown) => void;
      };
      detail?.draw?.(
        (rects) => overlayerModule.Overlayer.highlight(rects, { color: "#ffd400" }),
        {},
      );
    });
    view.addEventListener("load", (event) => {
      if (reading?.hash !== hash) return;
      const detail = (event as CustomEvent).detail as { doc?: Document; index?: number };
      if (detail?.doc && typeof detail.index === "number") {
        attachEpubSelection(view, detail.doc, detail.index, hash);
      }
      scheduleEpubAnnotationSync();
    });
    view.renderer?.setAttribute?.(
      "flow",
      readerOptions.mode === "scroll" ? "scrolled" : "paginated",
    );
    view.renderer?.setAttribute?.("max-column-count", String(readerOptions.columns));
    view.renderer?.setStyles(
      buildEpubStyles(readerOptions.fontSize, readerOptions.direction === "vertical"),
    );
    const restored = saved ? parseCfi(saved.locator, saved.percent) : { cfi: null, fraction: 0 };
    readPercent = restored.fraction;
    if (restored.cfi) lastCfi = restored.cfi;
    await view.init(
      restored.cfi
        ? { lastLocation: restored.cfi }
        : { lastLocation: { fraction: restored.fraction } },
    );
    if (reading?.hash === hash) scheduleEpubAnnotationSync();
  }

  async function epubStep(forward: boolean) {
    if (!epubView) return;
    try {
      if (forward) await epubView.next();
      else await epubView.prev();
    } catch {
      // ignore page-turn errors at book ends
    }
  }

  function stepReader(delta: number) {
    if (!reading) return;
    if (reading.format === "pdf") pdfStep(delta);
    else if (reading.format === "epub") void epubStep(delta > 0);
    else textStep(delta);
  }

  async function openBook(book: LibraryBook) {
    if (!canRead(book.format)) return;
    clearTimeout(saveTimer);
    clearTimeout(epubReloadTimer);
    cancelAnimationFrame(selectionFrame);
    settingsOpen = false;
    sheetBook = null;
    editing = false;
    draft = "";
    editError = null;
    annotations = [];
    pendingSelection = null;
    annotationError = null;
    notesOpen = false;
    epubBuffer = undefined;
    teardownPdf();
    teardownEpub();
    reading = book;
    readerLoading = true;
    readerError = null;
    readerText = "";
    readerHtml = "";
    readPercent = 0;
    void loadAnnotations(book.hash);
    try {
      const saved = await invoke<ProgressEntry | null>("get_progress", { hash: book.hash });
      if (reading?.hash !== book.hash) return;
      if (book.format === "epub") {
        const buffer = await invoke<ArrayBuffer>("read_book_bytes", { hash: book.hash });
        if (reading?.hash !== book.hash) return;
        await openEpub(buffer, saved, book.hash);
        return;
      }
      if (book.format === "pdf") {
        const buffer = await invoke<ArrayBuffer>("read_book_bytes", { hash: book.hash });
        if (reading?.hash !== book.hash) return;
        await openPdf(new Uint8Array(buffer), saved, book.hash);
        return;
      }
      const text = await invoke<string>("read_text", { hash: book.hash });
      if (reading?.hash !== book.hash) return;
      readerText = text;
      if (book.format === "markdown") {
        const rendered = marked.parse(text, { async: false, gfm: true });
        readerHtml = DOMPurify.sanitize(String(rendered));
      }
      await tick();
      if (readerOptions.mode === "paged") {
        textPage = 1;
        textPages = 1;
        layoutTextPages(1);
        const target = saved ? parsePdfPage(saved.locator, saved.percent, textPages) : 1;
        textPageTo(target, false);
      } else {
        const ratio = saved ? parseScrollRatio(saved.locator, saved.percent) : 0;
        readPercent = ratio;
        if (readerEl) {
          const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
          readerEl.scrollTop = max * ratio;
        }
      }
    } catch (cause) {
      readerError = `Could not open this book: ${String(cause)}`;
    } finally {
      if (reading?.hash === book.hash) readerLoading = false;
    }
  }

  function closeReader() {
    if (reading) {
      clearTimeout(saveTimer);
      void persistProgress(reading.hash, readPercent, currentLocator());
    }
    cancelAnimationFrame(scrollFrame);
    cancelAnimationFrame(selectionFrame);
    clearTimeout(epubReloadTimer);
    settingsOpen = false;
    editing = false;
    draft = "";
    editError = null;
    epubBuffer = undefined;
    pendingSelection = null;
    annotationError = null;
    notesOpen = false;
    annotations = [];
    teardownPdf();
    teardownEpub();
    reading = null;
    readerText = "";
    readerHtml = "";
    readerError = null;
    readerLoading = false;
  }

  function onReaderScroll() {
    if (!reading || editing) return;
    cancelAnimationFrame(scrollFrame);
    if (reading.format === "pdf") {
      if (readerOptions.mode !== "scroll") return;
      scrollFrame = requestAnimationFrame(() => {
        if (!reading || reading.format !== "pdf" || readerOptions.mode !== "scroll") return;
        const page = pdfPageFromScroll();
        if (page === pdfPage) return;
        pdfPage = page;
        readPercent = pdfPages > 0 ? page / pdfPages : 0;
        scheduleSave(reading.hash, readPercent, makePdfLocator(page, pdfPages));
      });
      return;
    }
    scrollFrame = requestAnimationFrame(() => {
      if (!reading || !readerEl || reading.format === "pdf") return;
      const ratio = scrollRatio(readerEl.scrollTop, readerEl.scrollHeight, readerEl.clientHeight);
      readPercent = ratio;
      scheduleSave(reading.hash, ratio, makeScrollLocator(ratio));
    });
  }

  function plural(count: number, word: string) {
    return `${count} ${word}${count === 1 ? "" : "s"}`;
  }

  function flashStatus(message: string) {
    status = message;
    clearTimeout(statusTimer);
    statusTimer = setTimeout(() => {
      status = null;
    }, 4500);
  }

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    try {
      localStorage.setItem(SIDEBAR_KEY, sidebarCollapsed ? "1" : "0");
    } catch {
      // ignore persistence failures
    }
  }

  function toggleOverview() {
    overviewCollapsed = !overviewCollapsed;
    try {
      localStorage.setItem(OVERVIEW_KEY, overviewCollapsed ? "1" : "0");
    } catch {
      // ignore persistence failures
    }
  }

  function setView(next: ViewMode) {
    view = next;
    try {
      localStorage.setItem(VIEW_KEY, next);
    } catch {
      // ignore persistence failures
    }
  }

  function selectBook(hash: string) {
    selectedHash = selectedHash === hash ? null : hash;
    confirmRemove = null;
  }

  // Touch / phone-width: one tap opens the book-plate sheet. Desktop keeps select.
  function onBookTap(book: LibraryBook) {
    if (isTouchLayout()) {
      confirmRemove = null;
      sheetBook = book;
      void tick().then(() => {
        const read = document.querySelector<HTMLButtonElement>(".book-sheet .read-button");
        (read ?? document.querySelector<HTMLButtonElement>(".book-sheet .step-button"))?.focus();
      });
    } else {
      selectBook(book.hash);
    }
  }

  // Double-click reads on desktop only; on touch the sheet's Read button is the path.
  function onBookOpen(book: LibraryBook) {
    if (!isTouchLayout()) void openBook(book);
  }

  function readFromSheet() {
    const book = sheetBook;
    sheetBook = null;
    confirmRemove = null;
    if (book) void openBook(book);
  }

  async function importFiles() {
    if (importing) return;
    error = null;
    status = null;
    clearTimeout(statusTimer);

    let picked: string | string[] | null = null;
    try {
      picked = await open({
        multiple: true,
        title: "Add books",
        filters: [
          { name: "Books", extensions: ["epub", "pdf", "md", "markdown", "txt"] },
        ],
      });
    } catch (cause) {
      error = `Could not open the file picker: ${String(cause)}`;
      return;
    }
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (paths.length === 0) return;

    importing = true;
    try {
      const summary = await invoke<ImportSummary>("import_files", { paths });
      await refresh();
      if (summary.imported === 0) {
        flashStatus(
          summary.alreadyPresent > 0
            ? `Nothing new — ${plural(summary.alreadyPresent, "book")} already in the library.`
            : "No supported books among the selected files.",
        );
      } else {
        const already = summary.alreadyPresent ? ` · ${summary.alreadyPresent} already present` : "";
        flashStatus(`Imported ${plural(summary.imported, "book")}${already}.`);
      }
    } catch (cause) {
      error = `Import failed: ${String(cause)}`;
    } finally {
      importing = false;
    }
  }

  async function removeSelected(book: LibraryBook) {
    if (removing) return;
    removing = book.hash;
    try {
      await invoke<boolean>("remove_book", { hash: book.hash });
      books = books.filter((entry) => entry.hash !== book.hash);
      if (progress[book.hash] !== undefined) {
        const next = { ...progress };
        delete next[book.hash];
        progress = next;
      }
      if (selectedHash === book.hash) selectedHash = null;
      if (sheetBook?.hash === book.hash) sheetBook = null;
      confirmRemove = null;
      flashStatus(`Removed “${titleFromPath(book.path)}” from the library — the file is still on disk.`);
    } catch (cause) {
      error = `Could not remove book: ${String(cause)}`;
    } finally {
      removing = null;
    }
  }

  function clearFilters() {
    query = "";
    formatFilter = "all";
  }

  function onKeydown(event: KeyboardEvent) {
    if (editing) {
      if (event.key === "Escape") {
        event.preventDefault();
        cancelEditing();
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        void saveEditing();
      }
      return;
    }
    if (event.key === "Escape") {
      if (pendingSelection) {
        pendingSelection = null;
        clearSelectionEverywhere();
      } else if (settingsOpen) {
        settingsOpen = false;
      } else if (notesOpen) {
        notesOpen = false;
      } else if (reading) {
        closeReader();
      } else if (sheetBook) {
        sheetBook = null;
      } else if (syncOpen) {
        closeSync();
      } else {
        selectedHash = null;
      }
      return;
    }
    if (isInteractiveTarget(event.target)) return;
    if (reading) {
      if (reading.format === "pdf") {
        if (event.ctrlKey || event.metaKey) {
          if (event.key === "=" || event.key === "+") {
            event.preventDefault();
            pdfStepZoom(1);
            return;
          }
          if (event.key === "-" || event.key === "_") {
            event.preventDefault();
            pdfStepZoom(-1);
            return;
          }
          if (event.key === "0") {
            event.preventDefault();
            setReaderOption({ pdfZoom: "fit-width" });
            return;
          }
        }
        if (!event.shiftKey && (event.key === "ArrowLeft" || event.key === "PageUp")) {
          event.preventDefault();
          pdfStep(-1);
        } else if (
          !event.shiftKey &&
          (event.key === "ArrowRight" || event.key === "PageDown" || event.key === " ")
        ) {
          event.preventDefault();
          pdfStep(1);
        }
      } else if (reading.format === "epub") {
        if (!event.shiftKey && (event.key === "ArrowLeft" || event.key === "PageUp")) {
          event.preventDefault();
          void epubStep(false);
        } else if (
          !event.shiftKey &&
          (event.key === "ArrowRight" || event.key === "PageDown" || event.key === " ")
        ) {
          event.preventDefault();
          void epubStep(true);
        }
      } else if (readerOptions.mode === "paged") {
        if (!event.shiftKey && (event.key === "ArrowLeft" || event.key === "PageUp")) {
          event.preventDefault();
          textStep(-1);
        } else if (
          !event.shiftKey &&
          (event.key === "ArrowRight" || event.key === "PageDown" || event.key === " ")
        ) {
          event.preventDefault();
          textStep(1);
        }
      }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "b") {
      event.preventDefault();
      toggleSidebar();
    }
  }

  const counts = $derived(formatCounts(books));
  const visible = $derived(sortBooks(filterBooks(books, query, formatFilter), sortMode));
  const selected = $derived(visible.find((book) => book.hash === selectedHash) ?? null);
  const totalSize = $derived(books.reduce((sum, book) => sum + book.size, 0));
  const viewTitle = $derived(formatFilter === "all" ? "Library" : formatName(formatFilter));
  const viewCount = $derived(
    visible.length === books.length
      ? `${plural(books.length, "book")} · ${formatBytes(totalSize)}`
      : `${visible.length} of ${plural(books.length, "book")}`,
  );
  const inProgress = $derived(
    books
      .filter((book) => (progress[book.hash] ?? 0) > 0.005)
      .sort((a, b) => (progress[b.hash] ?? 0) - (progress[a.hash] ?? 0)),
  );

  $effect(() => {
    if (loading) return;
    if (view === "gallery") {
      for (const book of visible) ensurePreview(book.hash, book.format);
      for (const book of inProgress.slice(0, 3)) ensurePreview(book.hash, book.format);
    } else if (selected) {
      ensurePreview(selected.hash, selected.format);
    }
  });

  $effect(() => {
    const hash = reading?.hash;
    const format = reading?.format;
    const mode = readerOptions.mode;
    const html = readerHtml;
    const text = readerText;
    const list = annotations;
    const isEditing = editing;
    if (!hash || isEditing) return;
    if (format === "pdf") {
      void mode;
      void list;
      void tick().then(() => {
        if (reading?.hash !== hash) return;
        refreshPdfAnnotationLayers();
      });
      return;
    }
    if (format === "epub") {
      void mode;
      void list;
      scheduleEpubAnnotationSync();
      return;
    }
    if (format !== "markdown" && format !== "txt") return;
    void mode;
    void html;
    void text;
    void list;
    void tick().then(() => {
      if (reading?.hash !== hash || editing) return;
      applyTextAnnotationMarks();
    });
  });
</script>

<svelte:head>
  <title>Spectacles</title>
</svelte:head>

<svelte:window
  onkeydown={onKeydown}
  onmousedown={onWindowMouseDown}
  onmouseup={scheduleSelectionProbe}
  onkeyup={scheduleSelectionProbe}
/>

<div class="stage">
{#if reading}
  <section
    class="reader"
    aria-label="Reader"
    in:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}
    out:fade={{ duration: prefersReducedMotion.current ? 0 : 120 }}
  >
    <header class="reader-bar">
      <button class="reader-back" type="button" onclick={closeReader} title="Back to library (Esc)">
        <span aria-hidden="true">←</span> Library
      </button>
      <div class="reader-title">
        <span class="reader-name">{titleFromPath(reading.path)}</span>
        <span class="reader-meta">{formatName(reading.format)} · {formatBytes(reading.size)}</span>
      </div>
      {#if !editing && (reading.format === "pdf" || ((reading.format === "epub" || reading.format === "markdown" || reading.format === "txt") && readerOptions.mode === "paged"))}
        <div class="page-controls">
          <button
            class="step-button"
            type="button"
            onclick={() => stepReader(-1)}
            disabled={reading.format === "pdf"
              ? pdfPage <= 1
              : reading.format === "epub"
                ? readerLoading
                : readerLoading || textPage <= 1}
            aria-label="Previous page"
            title="Previous page (←)"
          >
            ←
          </button>
          {#if reading.format === "pdf"}
            <span class="page-count">{pdfPage}{pdfShownCount() === 2 ? `–${pdfPage + 1}` : ""} / {pdfPages || "…"}</span>
          {:else if reading.format !== "epub"}
            <span class="page-count">{textPage} / {textPages}</span>
          {/if}
          <button
            class="step-button"
            type="button"
            onclick={() => stepReader(1)}
            disabled={reading.format === "pdf"
              ? pdfAtEnd()
              : reading.format === "epub"
                ? readerLoading
                : readerLoading || textPage >= textPages}
            aria-label="Next page"
            title="Next page (→)"
          >
            →
          </button>
        </div>
      {/if}
      {#if !editing && reading.format === "pdf"}
        <div class="zoom-controls">
          <button
            class="step-button"
            type="button"
            onclick={() => pdfStepZoom(-1)}
            disabled={typeof readerOptions.pdfZoom === "number" &&
              readerOptions.pdfZoom <= PDF_ZOOM_MIN}
            aria-label="Zoom out"
            title="Zoom out (Ctrl −)"
          >
            −
          </button>
          <span class="zoom-value" title="PDF zoom">{pdfZoomLabel(readerOptions.pdfZoom)}</span>
          <button
            class="step-button"
            type="button"
            onclick={() => pdfStepZoom(1)}
            disabled={typeof readerOptions.pdfZoom === "number" &&
              readerOptions.pdfZoom >= PDF_ZOOM_MAX}
            aria-label="Zoom in"
            title="Zoom in (Ctrl +)"
          >
            +
          </button>
        </div>
      {/if}
      {#if !editing}
        <button
          class="edit-button"
          class:primary={notesOpen}
          type="button"
          onclick={() => (notesOpen = !notesOpen)}
          aria-expanded={notesOpen}
          title="Highlights and notes"
        >
          Notes{annotations.length ? ` · ${annotations.length}` : ""}
        </button>
      {/if}
      {#if !editing}
        <button
          class="step-button"
          class:active={settingsOpen}
          type="button"
          onclick={() => (settingsOpen = !settingsOpen)}
          aria-label="Reading options"
          aria-expanded={settingsOpen}
          title="Reading options"
        >
          <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
            <path d="M2 4.5h7M12 4.5h2M2 8h2M7 8h7M2 11.5h5M10 11.5h4"></path>
            <circle cx="10.5" cy="4.5" r="1.5"></circle>
            <circle cx="5.5" cy="8" r="1.5"></circle>
            <circle cx="8.5" cy="11.5" r="1.5"></circle>
          </svg>
        </button>
      {/if}
      {#if reading.format === "markdown" && !editing}
        <button class="edit-button" type="button" onclick={startEditing} title="Edit Markdown">
          Edit
        </button>
      {/if}
      {#if editing}
        <button
          class="edit-button primary"
          type="button"
          onclick={() => void saveEditing()}
          disabled={saving}
        >
          {saving ? "Saving…" : "Save"}
        </button>
        <button class="edit-button" type="button" onclick={cancelEditing} disabled={saving}>
          Cancel
        </button>
      {/if}
      {#if !editing}
        <span class="reader-percent">{formatPercent(readPercent)}</span>
      {/if}
    </header>

    {#if settingsOpen}
      <button
        class="settings-scrim"
        type="button"
        aria-label="Close reading options"
        onclick={() => (settingsOpen = false)}
      ></button>
      <div class="settings-panel" role="dialog" aria-label="Reading options">
        <div class="option-row">
          <span class="option-label">Mode</span>
          <div class="option-group">
            <button
              type="button"
              class:active={readerOptions.mode === "paged"}
              onclick={() => setReaderOption({ mode: "paged" })}
            >
              Paged
            </button>
            <button
              type="button"
              class:active={readerOptions.mode === "scroll"}
              onclick={() => setReaderOption({ mode: "scroll" })}
            >
              Scroll
            </button>
          </div>
        </div>
        {#if reading.format === "pdf"}
          <div class="option-row">
            <span class="option-label">Zoom</span>
            <div class="option-group">
              <button
                type="button"
                class:active={readerOptions.pdfZoom === "fit-width"}
                onclick={() => setReaderOption({ pdfZoom: "fit-width" })}
              >
                Fit width
              </button>
              <button
                type="button"
                class:active={readerOptions.pdfZoom === "fit-page"}
                onclick={() => setReaderOption({ pdfZoom: "fit-page" })}
              >
                Fit page
              </button>
              <button
                type="button"
                class:active={readerOptions.pdfZoom === 100}
                onclick={() => setReaderOption({ pdfZoom: 100 })}
              >
                100%
              </button>
            </div>
          </div>
          {#if readerOptions.mode === "paged"}
            <div class="option-row">
              <span class="option-label">Pages</span>
              <div class="option-group">
                <button
                  type="button"
                  class:active={readerOptions.pdfSpread === 1}
                  onclick={() => setReaderOption({ pdfSpread: 1 })}
                >
                  Single
                </button>
                <button
                  type="button"
                  class:active={readerOptions.pdfSpread === 2}
                  onclick={() => setReaderOption({ pdfSpread: 2 })}
                >
                  Two-page
                </button>
              </div>
            </div>
          {/if}
        {/if}
        {#if reading.format === "epub"}
          <div class="option-row">
            <span class="option-label">Direction</span>
            <div class="option-group">
              <button
                type="button"
                class:active={readerOptions.direction === "horizontal"}
                onclick={() => setReaderOption({ direction: "horizontal" })}
              >
                Horizontal
              </button>
              <button
                type="button"
                class:active={readerOptions.direction === "vertical"}
                onclick={() => setReaderOption({ direction: "vertical" })}
              >
                Vertical
              </button>
            </div>
          </div>
          {#if readerOptions.mode === "paged"}
            <div class="option-row">
              <span class="option-label">Columns</span>
              <div class="option-group">
                <button
                  type="button"
                  class:active={readerOptions.columns === 1}
                  onclick={() => setReaderOption({ columns: 1 })}
                >
                  Single
                </button>
                <button
                  type="button"
                  class:active={readerOptions.columns === 2}
                  onclick={() => setReaderOption({ columns: 2 })}
                >
                  Spread
                </button>
              </div>
            </div>
          {/if}
        {/if}
        {#if reading.format === "epub" || reading.format === "markdown" || reading.format === "txt"}
          <div class="option-row">
            <span class="option-label">Text size</span>
            <div class="option-group size-group">
              <button
                type="button"
                onclick={() => setReaderOption({ fontSize: readerOptions.fontSize - 10 })}
                disabled={readerOptions.fontSize <= 80}
                aria-label="Decrease text size"
              >
                A−
              </button>
              <span class="option-value">{readerOptions.fontSize}%</span>
              <button
                type="button"
                onclick={() => setReaderOption({ fontSize: readerOptions.fontSize + 10 })}
                disabled={readerOptions.fontSize >= 160}
                aria-label="Increase text size"
              >
                A+
              </button>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    <div class="reader-stage">
      {#if reading.format === "epub"}
        <div class="epub-host" bind:this={epubHost}></div>
      {:else}
        <div
          class="reader-scroll"
          class:paged-text={!editing &&
            readerOptions.mode === "paged" &&
            (reading.format === "markdown" || reading.format === "txt")}
          bind:this={readerEl}
          onscroll={onReaderScroll}
        >
          {#if reading.format === "pdf"}
            {#if readerOptions.mode === "scroll"}
              <div class="pdf-scroll" bind:this={pdfScrollHost}></div>
            {:else}
              <div class="pdf-stage" bind:this={pdfPagedHost}></div>
            {/if}
          {:else if editing}
            <div class="editor-wrap">
              {#if editError}
                <p class="editor-error" role="alert">{editError}</p>
              {/if}
              <textarea
                class="md-editor"
                bind:this={editorEl}
                bind:value={draft}
                spellcheck="false"
                aria-label="Markdown source"
                onkeydown={onEditorKeydown}
              ></textarea>
            </div>
          {:else if readerOptions.mode === "paged"}
            <div class="text-paged" bind:this={pagedHost}>
              <div
                class="prose text-columns"
                bind:this={pagedContent}
                style="font-size: {(18 * readerOptions.fontSize) / 100}px"
              >
                {#if reading.format === "markdown"}
                  {@html readerHtml}
                {:else}
                  <div class="plain-text">{@html plainTextHtml}</div>
                {/if}
              </div>
            </div>
          {:else if reading.format === "markdown"}
            <article
              class="prose"
              style="font-size: {(18 * readerOptions.fontSize) / 100}px"
            >{@html readerHtml}</article>
          {:else}
            <div
              class="prose plain-text"
              style="font-size: {(18 * readerOptions.fontSize) / 100}px"
            >{@html plainTextHtml}</div>
          {/if}
        </div>
      {/if}
      {#if readerLoading}
        <p class="reader-overlay" role="status">Opening…</p>
      {:else if readerError}
        <p class="reader-overlay error">{readerError}</p>
      {/if}
      {#if notesOpen}
        <button
          class="notes-scrim"
          type="button"
          aria-label="Close highlights and notes"
          onclick={() => (notesOpen = false)}
        ></button>
        <aside class="notes-panel" aria-label="Highlights and notes">
          <header class="notes-head">
            <div>
              <p class="notes-title">Highlights &amp; notes</p>
              <p class="notes-sub">
                {annotations.length === 0
                  ? "None yet"
                  : `${annotations.length} ${annotations.length === 1 ? "entry" : "entries"}`}
              </p>
            </div>
            <button
              class="step-button"
              type="button"
              onclick={() => (notesOpen = false)}
              aria-label="Close highlights and notes"
              title="Close"
            >
              ×
            </button>
          </header>
          {#if annotationError}
            <p class="notes-error" role="alert">{annotationError}</p>
          {/if}
          {#if annotations.length === 0}
            <p class="notes-empty">
              Select text in the book, then choose <strong>Highlight</strong> or <strong>Note</strong>
              from the toolbar.
            </p>
          {:else}
            <ul class="notes-list">
              {#each annotations as annotation (annotation.id)}
                <li class="note-card">
                  <button
                    class="note-jump"
                    type="button"
                    onclick={() => void jumpToAnnotation(annotation)}
                    title="Go to highlight"
                  >
                    <span class="note-quote">{annotation.quote}</span>
                  </button>
                  <textarea
                    class="note-input"
                    rows="2"
                    placeholder="Add a note…"
                    value={annotation.note}
                    data-note-id={annotation.id}
                    aria-label={`Note for selected text`}
                    onblur={(event) => void saveAnnotationNote(annotation, event.currentTarget.value)}
                    onkeydown={(event) => {
                      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
                        event.preventDefault();
                        event.currentTarget.blur();
                      }
                    }}
                  ></textarea>
                  <div class="note-foot">
                    <span class="note-meta">{formatAdded(annotation.createdAt)}</span>
                    <button
                      class="note-delete"
                      type="button"
                      onclick={() => void deleteAnnotation(annotation)}
                    >
                      Delete
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </aside>
      {/if}
    </div>
    <div class="reader-progress" aria-hidden="true">
      <span style="width: {(readPercent * 100).toFixed(1)}%"></span>
    </div>
    {#if pendingSelection && !editing}
      <div
        class="selection-toolbar"
        role="toolbar"
        aria-label="Annotation actions"
        style="left: {pendingSelection.x}px; top: {pendingSelection.y}px"
      >
        <button
          type="button"
          onmousedown={(event) => event.preventDefault()}
          onclick={() => void createAnnotation(false)}
          disabled={savingAnnotation}
        >
          Highlight
        </button>
        <button
          type="button"
          onmousedown={(event) => event.preventDefault()}
          onclick={() => void createAnnotation(true)}
          disabled={savingAnnotation}
        >
          Note
        </button>
      </div>
    {/if}
  </section>
{:else}

<div
  class="shell"
  class:sidebar-collapsed={sidebarCollapsed}
  in:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}
  out:fade={{ duration: prefersReducedMotion.current ? 0 : 120 }}
>
  {#snippet brandMark()}
    <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
      <circle cx="6.5" cy="13" r="4"></circle>
      <circle cx="17.5" cy="13" r="4"></circle>
      <path d="M10.5 13c.5-.6 1-.9 1.5-.9s1 .3 1.5.9"></path>
      <path d="M2.2 10.5 4.5 6.5M21.8 10.5 19.5 6.5"></path>
    </svg>
  {/snippet}

  {#snippet collapseIcon()}
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
      <rect x="1.75" y="2.75" width="12.5" height="10.5"></rect>
      <line x1="5.75" y1="2.75" x2="5.75" y2="13.25"></line>
      <path d="M10.75 5.75 8.25 8l2.5 2.25"></path>
    </svg>
  {/snippet}

  {#snippet expandIcon()}
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
      <rect x="1.75" y="2.75" width="12.5" height="10.5"></rect>
      <line x1="5.75" y1="2.75" x2="5.75" y2="13.25"></line>
      <path d="M8.25 5.75 10.75 8l-2.5 2.25"></path>
    </svg>
  {/snippet}

  {#snippet allIcon()}
    <svg class="nav-icon" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
      <rect x="2" y="2" width="5" height="5"></rect>
      <rect x="9" y="2" width="5" height="5"></rect>
      <rect x="2" y="9" width="5" height="5"></rect>
      <rect x="9" y="9" width="5" height="5"></rect>
    </svg>
  {/snippet}

  {#snippet formatIcon(format: LibraryBook["format"])}
    {#if format === "epub"}
      <svg class="nav-icon" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
        <path d="M2.5 4.2c1.9-.8 3.6-.8 5.5 0 1.9-.8 3.6-.8 5.5 0v8c-1.9-.8-3.6-.8-5.5 0-1.9-.8-3.6-.8-5.5 0v-8Z"></path>
        <path d="M8 4.2v8"></path>
      </svg>
    {:else if format === "pdf"}
      <svg class="nav-icon" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
        <path d="M4 1.75h5.2L12.25 4.8v9.45H4V1.75Z"></path>
        <path d="M9 1.75V5h3.25"></path>
      </svg>
    {:else if format === "markdown"}
      <svg class="nav-icon" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
        <path d="M5.5 2.5 4 13.5M11 2.5l-1.5 11M2.5 6h11M2 10h11"></path>
      </svg>
    {:else}
      <svg class="nav-icon" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
        <path d="M2.5 4h11M2.5 8h11M2.5 12h7"></path>
      </svg>
    {/if}
  {/snippet}

  <aside class="sidebar" class:collapsed={sidebarCollapsed} aria-label="Library navigation">
    <div class="sidebar-expanded" aria-hidden={sidebarCollapsed} inert={sidebarCollapsed}>
      <div class="brand">
        <div class="brand-text">
          <span class="wordmark">Spectacles</span>
          <span class="tagline">Local reading library</span>
        </div>
        <button
          class="brand-toggle"
          type="button"
          onclick={toggleSidebar}
          aria-label="Collapse sidebar"
          aria-expanded={!sidebarCollapsed}
          title="Collapse sidebar (Ctrl+B)"
        >
          {@render collapseIcon()}
        </button>
      </div>

      <nav aria-label="Library filters">
        <p class="nav-label">Library</p>
        <button
          class="nav-item"
          class:active={formatFilter === "all"}
          type="button"
          aria-pressed={formatFilter === "all"}
          onclick={() => (formatFilter = "all")}
        >
          <span class="nav-format">
            {@render allIcon()}
            <span>All books</span>
          </span>
          <span class="nav-count">{books.length}</span>
        </button>

        {#if books.length > 0}
          <p class="nav-label">Formats</p>
          {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
            <button
              class="nav-item"
              class:active={formatFilter === format}
              type="button"
              aria-pressed={formatFilter === format}
              onclick={() => (formatFilter = format)}
            >
              <span class="nav-format">
                {@render formatIcon(format)}
                <span>{formatName(format)}</span>
              </span>
              <span class="nav-count">{counts[format]}</span>
            </button>
          {/each}
        {/if}
      </nav>
    </div>

    <div class="sidebar-rail" aria-hidden={!sidebarCollapsed} inert={!sidebarCollapsed}>
      <button
        class="rail-brand"
        type="button"
        onclick={toggleSidebar}
        aria-label="Expand sidebar"
        aria-expanded={!sidebarCollapsed}
        title="Expand sidebar (Ctrl+B)"
      >
        <span class="icon-glasses">{@render brandMark()}</span>
        <span class="icon-expand">{@render expandIcon()}</span>
      </button>
      <nav class="rail-nav" aria-label="Library filters">
        <button
          class="rail-item"
          class:active={formatFilter === "all"}
          type="button"
          aria-label="All books ({books.length})"
          aria-pressed={formatFilter === "all"}
          title="All books ({books.length})"
          onclick={() => (formatFilter = "all")}
        >
          {@render allIcon()}
        </button>
        {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
          <button
            class="rail-item"
            class:active={formatFilter === format}
            type="button"
            aria-label="{formatName(format)} ({counts[format]})"
            aria-pressed={formatFilter === format}
            title="{formatName(format)} ({counts[format]})"
            onclick={() => (formatFilter = format)}
          >
            {@render formatIcon(format)}
          </button>
        {/each}
      </nav>
    </div>
  </aside>

  <section class="main">
    <header class="topbar">
      <div class="topbar-left">
        <div class="view-head">
          <h1 class="view-title">{viewTitle}</h1>
          {#if !loading}<span class="view-count">{viewCount}</span>{/if}
        </div>
      </div>

      <div class="controls">
        {#if books.length > 0}
          <div class="filter-chips" role="group" aria-label="Format filters">
            <button
              class="chip"
              class:active={formatFilter === "all"}
              type="button"
              aria-pressed={formatFilter === "all"}
              onclick={() => (formatFilter = "all")}
            >
              All<span class="chip-count">{books.length}</span>
            </button>
            {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
              <button
                class="chip"
                class:active={formatFilter === format}
                type="button"
                aria-pressed={formatFilter === format}
                onclick={() => (formatFilter = format)}
              >
                {formatFormat(format)}<span class="chip-count">{counts[format]}</span>
              </button>
            {/each}
          </div>
        {/if}
        <div class="view-switch" role="group" aria-label="Library view">
          <button
            class="view-button"
            class:active={view === "gallery"}
            type="button"
            aria-label="Gallery view"
            aria-pressed={view === "gallery"}
            title="Gallery"
            onclick={() => setView("gallery")}
          >
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
              <rect x="2" y="2" width="5" height="5"></rect>
              <rect x="9" y="2" width="5" height="5"></rect>
              <rect x="2" y="9" width="5" height="5"></rect>
              <rect x="9" y="9" width="5" height="5"></rect>
            </svg>
          </button>
          <button
            class="view-button"
            class:active={view === "list"}
            type="button"
            aria-label="List view"
            aria-pressed={view === "list"}
            title="List"
            onclick={() => setView("list")}
          >
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
              <path d="M2 3.5h2M6.5 3.5h7.5M2 8h2M6.5 8h7.5M2 12.5h2M6.5 12.5h7.5"></path>
            </svg>
          </button>
        </div>

        <label class="search">
          <span class="sr-only">Search books</span>
          <input type="search" placeholder="Search titles" bind:value={query} />
        </label>

        <label class="sort">
          <span class="sr-only">Sort books</span>
          <select bind:value={sortMode}>
            <option value="newest">Newest</option>
            <option value="title">Title A–Z</option>
            <option value="size">Largest</option>
          </select>
        </label>

        <button
          class="sync-button"
          class:on={syncInfo?.configured}
          type="button"
          onclick={() => void openSync()}
          title="Sync progress, highlights and notes"
        >
          <span class="sync-dot" aria-hidden="true"></span>
          Sync{syncInfo?.pending ? ` · ${syncInfo.pending}` : ""}
        </button>

        {#if !loading && books.length > 0}
          <button class="action" type="button" onclick={importFiles} disabled={importing}>
            {importing ? "Importing…" : "Import files"}<span class="arrow" aria-hidden="true">→</span>
          </button>
        {/if}
      </div>
    </header>

    <div class="workspace">
      {#if importing}
        <div class="progress" aria-hidden="true"><span></span></div>
      {/if}

      {#if loading}
        <div class="gallery-pane" aria-busy="true">
          <p class="sr-only">Opening the catalogue…</p>
          <ul class="gallery" aria-hidden="true">
            {#each Array(9) as _, index (index)}
              <li>
                <span class="tile tile-skeleton">
                  <span class="tile-cover"><span class="skeleton"></span></span>
                  <span class="skeleton-line"></span>
                  <span class="skeleton-line short"></span>
                </span>
              </li>
            {/each}
          </ul>
        </div>
      {:else if books.length === 0}
        <div
          class="empty"
          in:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}
        >
          <div class="empty-copy">
            <h2>Nothing<br />on the shelf<br />yet.</h2>
            <p class="lede">
              Pick the books you want on the shelf and Spectacles will index them — one catalogue,
              stored on this machine.
            </p>
          </div>
          <aside class="field-card">
            <div>
              <p class="field-label">What goes in</p>
              <p class="field-formats">EPUB<br />PDF<br />MD</p>
            </div>
            <div class="field-foot">
              <p class="field-note">
                Content-hashed with BLAKE3, indexed in SQLite. Local-first — no account needed,
                sync is optional.
              </p>
              <button class="action" type="button" onclick={importFiles} disabled={importing}>
                {importing ? "Importing…" : "Import files"}
                <span class="arrow" aria-hidden="true">→</span>
              </button>
            </div>
          </aside>
        </div>
      {:else}
        {#if view === "gallery"}
          <div
            class="gallery-pane"
            in:fade={{ duration: prefersReducedMotion.current ? 0 : 130 }}
          >
            {#if inProgress.length > 0}
              <section class="continue-shelf" aria-label="Continue reading">
                <p class="continue-label">Continue reading</p>
                <div class="continue-row">
                  {#each inProgress.slice(0, 3) as book (book.hash)}
                    {@const shelfPreview = previews[book.hash]}
                    {@const shelfPercent = progress[book.hash] ?? 0}
                    <button class="continue-card" type="button" onclick={() => void openBook(book)}>
                      <span class="continue-cover" data-format={book.format}>
                        {#if canHavePreview(book.format) && shelfPreview === undefined}
                          <span class="skeleton" aria-hidden="true"></span>
                        {:else if shelfPreview}
                          <img src={shelfPreview} alt="" loading="lazy" decoding="async" />
                        {:else}
                          <span class="tile-initial" aria-hidden="true">
                            {titleFromPath(book.path).charAt(0).toUpperCase()}
                          </span>
                        {/if}
                      </span>
                      <span class="continue-info">
                        <span class="continue-title">{titleFromPath(book.path)}</span>
                        <span class="continue-progress" aria-hidden="true">
                          <span style="width: {(Math.min(1, shelfPercent) * 100).toFixed(1)}%"></span>
                        </span>
                        <span class="continue-meta">
                          {formatPercent(shelfPercent)} · Resume <span aria-hidden="true">→</span>
                        </span>
                      </span>
                    </button>
                  {/each}
                </div>
              </section>
            {/if}
            {#if visible.length === 0}
              <div class="no-matches">
                <p>No books match{query.trim() ? ` “${query.trim()}”` : ""}.</p>
                <button class="text-action" type="button" onclick={clearFilters}>Clear filters</button>
              </div>
            {:else}
              <ul class="gallery">
                {#each visible as book, index (book.hash)}
                  {@const preview = previews[book.hash]}
                  {@const readProgress = progress[book.hash] ?? 0}
                  <li
                    in:fly={{
                      y: prefersReducedMotion.current ? 0 : 10,
                      duration: prefersReducedMotion.current ? 0 : 160,
                      delay: prefersReducedMotion.current ? 0 : Math.min(index, 10) * 12,
                    }}
                    animate:flip={{ duration: prefersReducedMotion.current ? 0 : 160 }}
                  >
                    <button
                      class="tile"
                      class:selected={selectedHash === book.hash}
                      type="button"
                      aria-pressed={selectedHash === book.hash}
                      title={book.path}
                      onclick={() => onBookTap(book)}
                      ondblclick={() => onBookOpen(book)}
                    >
                      <span class="tile-cover" data-format={book.format}>
                        {#if canHavePreview(book.format) && preview === undefined}
                          <span class="skeleton" aria-hidden="true"></span>
                        {:else if preview}
                          <img src={preview} alt="" loading="lazy" decoding="async" />
                        {:else}
                          <span class="tile-format">{formatFormat(book.format)}</span>
                          <span class="tile-initial" aria-hidden="true">
                            {titleFromPath(book.path).charAt(0).toUpperCase()}
                          </span>
                        {/if}
                        {#if readProgress > 0.005}
                          <span
                            class="tile-progress"
                            style="width: {(Math.min(1, readProgress) * 100).toFixed(1)}%"
                          ></span>
                        {/if}
                      </span>
                      <span class="tile-title">{titleFromPath(book.path)}</span>
                      <span class="tile-meta">
                        {formatFormat(book.format)} · {formatBytes(book.size)}
                      </span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {:else}
          <div
            class="list-pane"
            in:fade={{ duration: prefersReducedMotion.current ? 0 : 130 }}
          >
            <div class="columns" aria-hidden="true">
              <span>№</span>
              <span>Title</span>
              <span>Format</span>
              <span>Size</span>
              <span>Added</span>
            </div>

            {#if visible.length === 0}
              <div class="no-matches">
                <p>No books match{query.trim() ? ` “${query.trim()}”` : ""}.</p>
                <button class="text-action" type="button" onclick={clearFilters}>Clear filters</button>
              </div>
            {:else}
              <ul class="rows">
                {#each visible as book, index (book.hash)}
                  <li
                    in:fly={{
                      y: prefersReducedMotion.current ? 0 : 5,
                      duration: prefersReducedMotion.current ? 0 : 140,
                      delay: prefersReducedMotion.current ? 0 : Math.min(index, 6) * 10,
                    }}
                    animate:flip={{ duration: prefersReducedMotion.current ? 0 : 140 }}
                  >
                    <button
                      class="row"
                      class:selected={selectedHash === book.hash}
                      type="button"
                      aria-pressed={selectedHash === book.hash}
                      title={book.path}
                      onclick={() => onBookTap(book)}
                      ondblclick={() => onBookOpen(book)}
                    >
                      <span class="num">{String(index + 1).padStart(2, "0")}</span>
                      <span class="row-title">{titleFromPath(book.path)}</span>
                      <span class="row-format">
                        <span class="swatch" data-format={book.format} aria-hidden="true"></span>{formatFormat(
                          book.format,
                        )}
                      </span>
                      <span class="size">{formatBytes(book.size)}</span>
                      <span class="added">{formatAdded(book.addedAt)}</span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}

        <aside class="overview" class:collapsed={overviewCollapsed} aria-label="Overview">
          <div class="overview-expanded" aria-hidden={overviewCollapsed} inert={overviewCollapsed}>
            <div class="overview-tools">
              <button
                class="overview-collapse"
                type="button"
                onclick={toggleOverview}
                aria-label="Collapse overview"
                aria-expanded={!overviewCollapsed}
                title="Collapse overview"
              >
                <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                  <rect x="1.75" y="2.75" width="12.5" height="10.5"></rect>
                  <line x1="10.25" y1="2.75" x2="10.25" y2="13.25"></line>
                  <path d="M6.5 5.75 9 8l-2.5 2.25"></path>
                </svg>
              </button>
            </div>
            {#key selected?.hash ?? "summary"}
              <div
                class="overview-body"
                in:fade={{ duration: prefersReducedMotion.current ? 0 : 140 }}
              >
              {#if selected}
                {@const detailPreview = previews[selected.hash]}
                <div class="plate" data-format={selected.format}>
                  {#if canHavePreview(selected.format) && detailPreview === undefined}
                    <span class="skeleton" aria-hidden="true"></span>
                  {:else if detailPreview}
                    <img src={detailPreview} alt="" decoding="async" />
                  {:else}
                    <span class="plate-format">{formatFormat(selected.format)}</span>
                    <span class="plate-initial" aria-hidden="true">
                      {titleFromPath(selected.path).charAt(0).toUpperCase()}
                    </span>
                  {/if}
                </div>
                <h2 class="detail-title">{titleFromPath(selected.path)}</h2>
                {#if canRead(selected.format)}
                  <button class="read-button" type="button" onclick={() => openBook(selected)}>
                    Read <span aria-hidden="true">→</span>
                  </button>
                {/if}
                <dl class="facts">
                  <div><dt>Format</dt><dd>{formatName(selected.format)}</dd></div>
                  <div><dt>Size</dt><dd>{formatBytes(selected.size)}</dd></div>
                  <div><dt>Added</dt><dd>{formatAdded(selected.addedAt)}</dd></div>
                  <div><dt>Hash</dt><dd class="mono break">{selected.hash.slice(0, 16)}…</dd></div>
                  <div><dt>Path</dt><dd class="mono break">{selected.path}</dd></div>
                </dl>
                {#if confirmRemove === selected.hash}
                  <div class="remove-confirm">
                    <p>Remove from the library? The file stays on disk.</p>
                    <div class="remove-actions">
                      <button
                        class="danger"
                        type="button"
                        onclick={() => void removeSelected(selected)}
                        disabled={removing === selected.hash}
                      >
                        {removing === selected.hash ? "Removing…" : "Remove"}
                      </button>
                      <button
                        class="keep"
                        type="button"
                        onclick={() => (confirmRemove = null)}
                        disabled={removing === selected.hash}
                      >
                        Keep
                      </button>
                    </div>
                  </div>
                {:else}
                  <button
                    class="remove-button"
                    type="button"
                    onclick={() => (confirmRemove = selected.hash)}
                  >
                    Remove from library
                  </button>
                {/if}
              {:else}
                <p class="overview-label">Overview</p>
                <p class="overview-count">{String(books.length).padStart(2, "0")}</p>
                <p class="overview-count-label">
                  {books.length === 1 ? "book" : "books"} · {formatBytes(totalSize)} on this machine
                </p>
                <p class="overview-hint">Click a book to inspect it. Double-click to read.</p>

                <div class="overview-section">
                  <p class="overview-label">Formats</p>
                  {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
                    <p class="overview-format">
                      <span class="swatch" data-format={format} aria-hidden="true"></span>{formatName(format)}
                      <span class="overview-format-count">{counts[format]}</span>
                    </p>
                  {/each}
                </div>

                {#if inProgress.length > 0}
                  <div class="overview-section">
                    <p class="overview-label">In progress</p>
                    {#each inProgress as book (book.hash)}
                      <button
                        class="overview-progress"
                        type="button"
                        onclick={() => {
                          selectedHash = book.hash;
                          confirmRemove = null;
                        }}
                      >
                        <span class="overview-progress-title">{titleFromPath(book.path)}</span>
                        <span class="overview-progress-value">
                          {formatPercent(progress[book.hash] ?? 0)}
                        </span>
                      </button>
                    {/each}
                  </div>
                {/if}
              {/if}
              </div>
            {/key}
          </div>

          <div class="overview-rail" aria-hidden={!overviewCollapsed} inert={!overviewCollapsed}>
            <button
              class="overview-expand"
              type="button"
              onclick={toggleOverview}
              aria-label="Expand overview"
              aria-expanded={!overviewCollapsed}
              title="Expand overview"
            >
              <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
                <rect x="1.75" y="2.75" width="12.5" height="10.5"></rect>
                <line x1="10.25" y1="2.75" x2="10.25" y2="13.25"></line>
                <path d="M9.5 5.75 7 8l2.5 2.25"></path>
              </svg>
            </button>
            <p class="rail-label">Overview</p>
          </div>
        </aside>
      {/if}
    </div>

    {#if error || status}
      <footer
        class="messagebar"
        class:error={!!error}
        role="status"
        aria-live="polite"
        in:fly={{ y: prefersReducedMotion.current ? 0 : 8, duration: prefersReducedMotion.current ? 0 : 160 }}
        out:fade={{ duration: prefersReducedMotion.current ? 0 : 120 }}
      >
        <span class="dot" class:error={!!error} aria-hidden="true"></span>
        <span class="message-text">{error ?? status}</span>
      </footer>
    {/if}

    <button
      class="import-stamp"
      type="button"
      onclick={importFiles}
      disabled={importing}
      aria-label="Import files"
      title="Import files"
    >
      <span class="stamp-plus" aria-hidden="true">＋</span>
      <span class="stamp-label">{importing ? "…" : "Add"}</span>
    </button>
  </section>
</div>

{#if syncOpen}
  <button class="sync-scrim" type="button" aria-label="Close sync" onclick={closeSync}></button>
  <div class="sync-dialog" role="dialog" aria-modal="true" aria-label="Sync">
    <header class="sync-head">
      <div>
        <p class="sync-label">Sync</p>
        <p class="sync-sub">LAN or your own server · local-first</p>
      </div>
      <button class="step-button" type="button" onclick={closeSync} aria-label="Close sync" title="Close">
        ×
      </button>
    </header>
    {#if syncInfo?.configured}
      <dl class="sync-facts">
        <div><dt>Server</dt><dd class="mono break">{syncInfo.serverUrl}</dd></div>
        <div><dt>Account</dt><dd>{syncInfo.username}</dd></div>
        <div>
          <dt>Last sync</dt>
          <dd>{syncInfo.lastSyncAt ? formatAdded(syncInfo.lastSyncAt) : "Never"}</dd>
        </div>
        <div>
          <dt>Waiting</dt>
          <dd>{syncInfo.pending} {syncInfo.pending === 1 ? "change" : "changes"}</dd>
        </div>
      </dl>
      {#if syncError}
        <p class="sync-error" role="alert">{syncError}</p>
      {/if}
      {#if syncMessage}
        <p class="sync-message" role="status">{syncMessage}</p>
      {/if}
      <div class="sync-actions">
        <button
          class="sync-primary"
          type="button"
          onclick={() => void runSync(true)}
          disabled={syncBusy}
        >
          {syncBusy ? "Syncing…" : "Sync now"}
        </button>
        <button
          class="sync-secondary"
          type="button"
          onclick={() => void signOutSync()}
          disabled={syncBusy}
        >
          Sign out
        </button>
      </div>
    {:else}
      <form
        class="sync-form"
        onsubmit={(event) => {
          event.preventDefault();
          void submitSync("login");
        }}
      >
        <label class="sync-field">
          <span>Server URL</span>
          <input
            type="url"
            inputmode="url"
            placeholder="http://192.168.1.10:8787"
            bind:value={syncUrl}
            disabled={syncBusy}
            autocomplete="off"
            spellcheck="false"
          />
        </label>
        <label class="sync-field">
          <span>Username</span>
          <input
            type="text"
            bind:value={syncUsername}
            disabled={syncBusy}
            autocomplete="username"
            spellcheck="false"
          />
        </label>
        <label class="sync-field">
          <span>Password</span>
          <input
            type="password"
            bind:value={syncPassword}
            disabled={syncBusy}
            autocomplete="current-password"
          />
        </label>
        {#if syncError}
          <p class="sync-error" role="alert">{syncError}</p>
        {/if}
        {#if syncMessage}
          <p class="sync-message" role="status">{syncMessage}</p>
        {/if}
        <p class="sync-hint">
          Both devices need the same server and account. Books, progress, highlights and notes
          sync through the server to your other devices. Use the LAN address of the machine
          running <code>spectacles-sync</code> — create an account on the first device, then sign
          in with that account on your other devices.
        </p>
        <div class="sync-actions">
          <button class="sync-primary" type="submit" disabled={syncBusy}>
            {syncBusy ? "Signing in…" : "Sign in"}
          </button>
          <button
            class="sync-secondary"
            type="button"
            onclick={() => void submitSync("register")}
            disabled={syncBusy}
          >
            Create account
          </button>
        </div>
      </form>
    {/if}
  </div>
{/if}

{#if sheetBook}
  {@const book = sheetBook}
  {@const sheetPreview = previews[book.hash]}
  <button
    class="book-scrim"
    type="button"
    aria-label="Close book details"
    onclick={() => (sheetBook = null)}
  ></button>
  <div class="book-sheet" role="dialog" aria-modal="true" aria-label="Book details">
    <header class="book-sheet-head">
      <div class="plate" data-format={book.format}>
        {#if canHavePreview(book.format) && sheetPreview === undefined}
          <span class="skeleton" aria-hidden="true"></span>
        {:else if sheetPreview}
          <img src={sheetPreview} alt="" decoding="async" />
        {:else}
          <span class="plate-format">{formatFormat(book.format)}</span>
          <span class="plate-initial" aria-hidden="true">
            {titleFromPath(book.path).charAt(0).toUpperCase()}
          </span>
        {/if}
      </div>
      <div class="book-sheet-id">
        <h2 class="detail-title">{titleFromPath(book.path)}</h2>
        <p class="book-sheet-meta">{formatName(book.format)} · {formatBytes(book.size)}</p>
      </div>
      <button
        class="step-button"
        type="button"
        onclick={() => (sheetBook = null)}
        aria-label="Close book details"
        title="Close"
      >
        ×
      </button>
    </header>
    {#if canRead(book.format)}
      <button class="read-button" type="button" onclick={readFromSheet}>
        Read <span aria-hidden="true">→</span>
      </button>
    {/if}
    <dl class="facts">
      <div><dt>Added</dt><dd>{formatAdded(book.addedAt)}</dd></div>
      <div><dt>Hash</dt><dd class="mono break">{book.hash.slice(0, 16)}…</dd></div>
      <div><dt>Path</dt><dd class="mono break">{book.path}</dd></div>
    </dl>
    {#if confirmRemove === book.hash}
      <div class="remove-confirm">
        <p>Remove from the library? The file stays on disk.</p>
        <div class="remove-actions">
          <button
            class="danger"
            type="button"
            onclick={() => void removeSelected(book)}
            disabled={removing === book.hash}
          >
            {removing === book.hash ? "Removing…" : "Remove"}
          </button>
          <button
            class="keep"
            type="button"
            onclick={() => (confirmRemove = null)}
            disabled={removing === book.hash}
          >
            Keep
          </button>
        </div>
      </div>
    {:else}
      <button class="remove-button" type="button" onclick={() => (confirmRemove = book.hash)}>
        Remove from library
      </button>
    {/if}
  </div>
{/if}

{/if}
</div>

<style>
  :global(body) {
    overflow: hidden;
  }

  .shell {
    display: flex;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
  }

  /* ---------- Sidebar (collapsible) ---------- */

  .sidebar {
    position: relative;
    flex: none;
    width: 228px;
    overflow: hidden;
    background: var(--surface);
    box-shadow: inset -1.5px 0 0 var(--ink);
    /* The width snaps: animating it reflowed the whole workspace (gallery grid,
       previews) every frame. Inner panels still fade/slide on the compositor. */
  }

  .sidebar.collapsed {
    width: 56px;
  }

  .sidebar-expanded {
    display: flex;
    flex-direction: column;
    width: 228px;
    height: 100%;
    min-height: 0;
    transition:
      opacity 110ms ease,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .sidebar.collapsed .sidebar-expanded {
    opacity: 0;
    transform: translateX(-14px);
    pointer-events: none;
  }

  .sidebar-rail {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 56px;
    opacity: 0;
    pointer-events: none;
    transform: translateX(10px);
    transition:
      opacity 120ms ease,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .sidebar.collapsed .sidebar-rail {
    opacity: 1;
    pointer-events: auto;
    transform: translateX(0);
    transition:
      opacity 140ms ease 50ms,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .rail-brand {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 82px;
    padding: 0;
    border: 0;
    border-bottom: 1.5px solid var(--ink);
    border-radius: 0;
    background: transparent;
    color: var(--field);
    cursor: pointer;
    transition:
      background 140ms ease,
      color 140ms ease;
  }

  .rail-brand:hover,
  .rail-brand:focus-visible {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
    color: var(--ink);
  }

  .rail-brand .icon-glasses,
  .rail-brand .icon-expand {
    position: absolute;
    display: inline-flex;
    transition:
      opacity 140ms ease,
      transform 180ms cubic-bezier(0.32, 0.72, 0, 1);
  }

  .rail-brand .icon-expand {
    opacity: 0;
    transform: translateX(-6px) scale(0.86);
  }

  .rail-brand:hover .icon-glasses,
  .rail-brand:focus-visible .icon-glasses {
    opacity: 0;
    transform: scale(0.9);
  }

  .rail-brand:hover .icon-expand,
  .rail-brand:focus-visible .icon-expand {
    opacity: 1;
    transform: translateX(0) scale(1);
  }

  .rail-nav {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 14px 0;
  }

  .rail-item {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease,
      transform 90ms ease;
  }

  .rail-item:hover {
    background: color-mix(in srgb, var(--ink) 8%, transparent);
  }

  .rail-item.active {
    background: var(--ink);
    color: var(--paper);
  }

  .rail-item:active {
    transform: scale(0.92);
  }

  .brand {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    height: 82px;
    padding: 18px 12px 16px 20px;
    border-bottom: 1.5px solid var(--ink);
  }

  .brand-text {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .brand-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    transition:
      background 140ms ease,
      color 140ms ease,
      border-color 140ms ease,
      transform 90ms ease;
  }

  .brand-toggle:hover {
    border-color: var(--ink);
    background: var(--ink);
    color: var(--paper);
  }

  .brand-toggle:active {
    transform: scale(0.92);
  }

  .wordmark {
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 32px;
    line-height: 0.82;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .tagline {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 14px 12px;
    overflow-y: auto;
  }

  .nav-label {
    margin: 12px 8px 6px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .nav-label:first-child {
    margin-top: 0;
  }

  .nav-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px;
    border: 0;
    border-radius: 0;
    background: transparent;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease;
  }

  .nav-item:hover {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }

  .nav-item.active {
    background: var(--ink);
    color: var(--paper);
  }

  .nav-format {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }

  .nav-icon {
    flex: none;
  }

  .nav-count {
    font-family: var(--f-mono);
    font-size: 11px;
    opacity: 0.65;
  }

  /* ---------- Main pane ---------- */

  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px clamp(16px, 2.4vw, 28px);
    border-bottom: 1.5px solid var(--ink);
  }

  .topbar-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .view-head {
    display: flex;
    align-items: baseline;
    gap: 12px;
    min-width: 0;
  }

  .view-title {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 28px;
    line-height: 0.85;
    letter-spacing: 0.01em;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .view-count {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    white-space: nowrap;
  }

  .controls {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    flex-wrap: wrap;
  }

  .view-switch {
    display: inline-flex;
    border: 1px solid var(--line);
    transition: border-color 120ms ease;
  }

  .view-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 30px;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease,
      transform 80ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .view-button:hover {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
    color: var(--ink);
  }

  .view-button.active {
    background: var(--ink);
    color: var(--paper);
  }

  .view-button:active {
    transform: scale(0.92);
  }

  .search input {
    width: 180px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-size: 13px;
    transition:
      border-color 140ms ease,
      outline-color 140ms ease;
  }

  .search input::placeholder {
    color: var(--muted);
  }

  .search input:focus-visible {
    border-color: var(--field);
    box-shadow: none;
    outline: 2px solid var(--field);
    outline-offset: -1px;
  }

  .sort select {
    height: 32px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    cursor: pointer;
    transition: border-color 140ms ease;
  }

  .sort select:hover {
    border-color: var(--ink);
  }

  .action {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 12px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--ink);
    color: var(--paper);
    font-family: var(--f-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 150ms ease,
      border-color 150ms ease,
      color 150ms ease,
      transform 90ms ease;
  }

  .action:hover:not(:disabled) {
    background: var(--field);
    border-color: var(--field);
    color: var(--on-field);
  }

  .action:active:not(:disabled) {
    transform: scale(0.97);
  }

  .action:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .arrow {
    font-family: var(--f-body);
    font-size: 15px;
    line-height: 1;
  }

  .sync-button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 32px;
    padding: 0 11px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      border-color 130ms ease,
      background 130ms ease,
      color 130ms ease;
  }

  .sync-button:hover,
  .sync-button.on {
    border-color: var(--ink);
  }

  .sync-dot {
    width: 7px;
    height: 7px;
    border: 1px solid var(--muted);
  }

  .sync-button.on .sync-dot {
    border-color: var(--field);
    background: var(--field);
  }

  .sync-scrim {
    position: fixed;
    inset: 0;
    z-index: 30;
    padding: 0;
    border: 0;
    background: color-mix(in srgb, var(--ink) 34%, transparent);
    cursor: default;
    animation: sync-scrim-in 140ms ease;
  }

  @keyframes sync-scrim-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .sync-dialog {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: 31;
    width: min(440px, 92vw);
    max-height: 86dvh;
    overflow-y: auto;
    padding: 20px 22px 22px;
    border: 1.5px solid var(--ink);
    background: var(--paper);
    box-shadow: 0 32px 64px -36px color-mix(in srgb, var(--ink) 70%, transparent);
    transform: translate(-50%, -50%);
    animation: preview-in 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .sync-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 16px;
  }

  .sync-label {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
  }

  .sync-sub {
    margin: 5px 0 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .sync-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .sync-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .sync-field input {
    height: 36px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: var(--surface);
    color: var(--ink);
    font-family: var(--f-body);
    font-size: 14px;
    letter-spacing: 0;
    text-transform: none;
  }

  .sync-field input:focus-visible {
    border-color: var(--field);
    outline: 1.5px solid var(--field);
    outline-offset: -1px;
    box-shadow: none;
  }

  .sync-facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0 0 16px;
  }

  .sync-facts div {
    display: grid;
    grid-template-columns: 84px minmax(0, 1fr);
    gap: 10px;
    align-items: baseline;
  }

  .sync-facts dt {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .sync-facts dd {
    margin: 0;
    font-size: 13px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .sync-facts dd.mono {
    font-family: var(--f-mono);
    font-size: 11px;
    color: var(--muted);
  }

  .sync-hint {
    margin: 0;
    font-size: 12px;
    line-height: 1.55;
    color: var(--muted);
  }

  .sync-hint code {
    font-family: var(--f-mono);
    font-size: 11px;
    color: var(--ink);
  }

  .sync-error,
  .sync-message {
    margin: 0 0 12px;
    font-family: var(--f-mono);
    font-size: 10px;
    line-height: 1.5;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .sync-error {
    color: var(--danger);
  }

  .sync-message {
    color: var(--muted);
  }

  .sync-form .sync-error,
  .sync-form .sync-message {
    margin: 0;
  }

  .sync-actions {
    display: flex;
    gap: 8px;
    margin-top: 16px;
  }

  .sync-form .sync-actions {
    margin-top: 4px;
  }

  .sync-actions button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 34px;
    padding: 0 14px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 130ms ease,
      color 130ms ease,
      border-color 130ms ease,
      opacity 130ms ease;
  }

  .sync-primary {
    background: var(--ink);
    color: var(--paper);
  }

  .sync-primary:hover:not(:disabled) {
    border-color: var(--field);
    background: var(--field);
    color: var(--on-field);
  }

  .sync-secondary {
    background: transparent;
    color: var(--ink);
  }

  .sync-secondary:hover:not(:disabled) {
    background: var(--ink);
    color: var(--paper);
  }

  .sync-actions button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .workspace {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
  }

  /* Indeterminate import bar */
  .progress {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    z-index: 3;
    height: 2px;
    overflow: hidden;
    pointer-events: none;
  }

  .progress span {
    display: block;
    width: 28%;
    height: 100%;
    background: var(--field);
    animation: progress-slide 1.05s cubic-bezier(0.65, 0, 0.35, 1) infinite;
  }

  @keyframes progress-slide {
    from {
      transform: translateX(-110%);
    }
    to {
      transform: translateX(460%);
    }
  }

  /* ---------- Empty state ---------- */

  .empty {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(0, 1.1fr) minmax(260px, 0.9fr);
    gap: clamp(20px, 4vw, 48px);
    align-items: stretch;
    padding: clamp(20px, 4vw, 44px) clamp(16px, 2.4vw, 28px);
    overflow-y: auto;
  }

  .empty h2 {
    margin: 0 0 16px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(44px, 6.5vw, 84px);
    line-height: 0.84;
    letter-spacing: -0.005em;
    text-transform: uppercase;
  }

  .lede {
    margin: 0;
    max-width: 36ch;
    font-size: 16px;
    line-height: 1.5;
    color: var(--muted);
  }

  .field-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 24px;
    min-height: 280px;
    padding: clamp(18px, 2.2vw, 28px);
    background: var(--field);
    color: var(--on-field);
  }

  .field-label {
    margin: 0 0 12px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }

  .field-formats {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(40px, 4.6vw, 64px);
    line-height: 0.84;
    text-transform: uppercase;
  }

  .field-foot {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 16px;
  }

  .field-note {
    margin: 0;
    max-width: 30ch;
    font-size: 13px;
    line-height: 1.45;
  }

  .field-card .action {
    background: var(--on-field);
    border-color: var(--on-field);
    color: var(--field);
  }

  .field-card .action:hover:not(:disabled) {
    background: transparent;
    color: var(--on-field);
  }

  /* ---------- List pane ---------- */

  .list-pane {
    flex: 1;
    min-width: 0;
    padding: 0 clamp(16px, 2.4vw, 28px) 24px;
    overflow-y: auto;
  }

  .columns,
  .row {
    display: grid;
    grid-template-columns: 44px minmax(0, 1fr) 92px 84px 112px;
    align-items: baseline;
    column-gap: 12px;
  }

  .columns {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 12px 0 8px;
    border-bottom: 1.5px solid var(--ink);
    background: var(--paper);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    width: 100%;
    padding: 11px 0;
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: background 130ms ease;
  }

  .row:hover {
    background: color-mix(in srgb, var(--ink) 8%, transparent);
  }

  .row.selected {
    background: var(--ink);
    color: var(--paper);
  }

  .row .num {
    font-family: var(--f-display);
    font-weight: 700;
    font-size: 22px;
    line-height: 0.8;
    color: var(--muted);
    transition: color 130ms ease, opacity 130ms ease;
  }

  .row-title {
    overflow: hidden;
    font-size: 15px;
    font-weight: 500;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-format,
  .row .size,
  .row .added {
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .row-format {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .row .size,
  .row .added {
    color: var(--muted);
    transition: color 130ms ease, opacity 130ms ease;
  }

  .row.selected .num,
  .row.selected .size,
  .row.selected .added {
    color: var(--paper);
    opacity: 0.7;
  }

  .row.selected .swatch {
    background: var(--paper);
  }

  .row.selected .swatch[data-format="markdown"],
  .row.selected .swatch[data-format="txt"] {
    background: transparent;
    border-color: var(--paper);
  }

  .no-matches {
    padding: 20px 0;
    font-size: 14px;
    color: var(--muted);
  }

  .no-matches p {
    margin: 0 0 9px;
  }

  .text-action {
    padding: 0;
    border: 0;
    background: none;
    color: var(--field);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }

  /* ---------- Gallery pane ---------- */

  .gallery-pane {
    flex: 1;
    min-width: 0;
    padding: 20px clamp(16px, 2.4vw, 28px) 28px;
    overflow-y: auto;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(172px, 1fr));
    gap: clamp(16px, 2vw, 26px) clamp(14px, 1.8vw, 24px);
    margin: 0;
    padding: 0;
    list-style: none;
    align-content: start;
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }

  .tile-cover {
    position: relative;
    display: flex;
    align-items: flex-end;
    aspect-ratio: 2 / 3;
    width: 100%;
    overflow: hidden;
    border: 1px solid var(--line);
    background: var(--surface);
    transition:
      transform 170ms cubic-bezier(0.2, 0.8, 0.2, 1),
      box-shadow 170ms ease,
      border-color 130ms ease;
  }

  .tile-cover[data-format="epub"] {
    border-color: transparent;
    background: var(--field);
    color: var(--on-field);
  }

  .tile-cover[data-format="pdf"] {
    border-color: transparent;
    background: var(--ink);
    color: var(--paper);
  }

  .tile:hover .tile-cover {
    transform: translateY(-3px);
    border-color: color-mix(in srgb, var(--ink) 35%, transparent);
    box-shadow: 0 16px 30px -24px color-mix(in srgb, var(--ink) 65%, transparent);
  }

  .tile:active .tile-cover {
    transform: translateY(-1px) scale(0.995);
  }

  .tile.selected .tile-cover {
    border-color: var(--field);
    box-shadow: 0 0 0 1.5px var(--field);
  }

  .tile:hover .tile-title {
    color: var(--field);
  }

  .tile.selected .tile-title {
    color: var(--field);
  }

  .tile-cover img,
  .plate img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    background: var(--surface);
    object-fit: contain;
    animation: preview-in 220ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  @keyframes preview-in {
    from {
      opacity: 0;
      transform: scale(1.025);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  .skeleton {
    position: absolute;
    inset: 0;
    background: linear-gradient(
      100deg,
      color-mix(in srgb, var(--ink) 5%, transparent) 30%,
      color-mix(in srgb, var(--ink) 11%, transparent) 45%,
      color-mix(in srgb, var(--ink) 5%, transparent) 60%
    );
    background-size: 220% 100%;
    animation: shimmer 1.05s linear infinite;
  }

  @keyframes shimmer {
    from {
      background-position: 130% 0;
    }
    to {
      background-position: -110% 0;
    }
  }

  .tile-format {
    position: relative;
    padding: 10px 11px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }

  .tile-initial {
    position: absolute;
    top: -4px;
    right: 6px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 84px;
    line-height: 0.8;
    opacity: 0.16;
    user-select: none;
  }

  .tile-cover[data-format="pdf"] .tile-initial {
    opacity: 0.22;
  }

  .tile-title {
    display: -webkit-box;
    overflow: hidden;
    font-size: 13px;
    font-weight: 500;
    line-height: 1.3;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
    transition: color 120ms ease;
  }

  .tile-meta {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }

  /* ---------- Right sidebar: overview ---------- */

  .overview {
    position: relative;
    flex: none;
    width: 340px;
    overflow: hidden;
    border-left: 1.5px solid var(--ink);
    /* Width snaps (see .sidebar); content transitions stay compositor-only. */
  }

  .overview.collapsed {
    width: 48px;
  }

  .overview-expanded {
    display: flex;
    flex-direction: column;
    width: 340px;
    height: 100%;
    min-height: 0;
    transition:
      opacity 110ms ease,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .overview.collapsed .overview-expanded {
    opacity: 0;
    transform: translateX(14px);
    pointer-events: none;
  }

  .overview-tools {
    display: flex;
    flex: none;
    justify-content: flex-end;
    padding: 10px 14px 0;
  }

  .overview-collapse,
  .overview-expand {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    transition:
      background 130ms ease,
      color 130ms ease,
      border-color 130ms ease,
      transform 80ms ease;
  }

  .overview-expand {
    width: 32px;
    height: 32px;
  }

  .overview-collapse:hover,
  .overview-expand:hover {
    border-color: var(--ink);
    background: var(--ink);
    color: var(--paper);
  }

  .overview-collapse:active,
  .overview-expand:active {
    transform: scale(0.92);
  }

  .overview-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 4px 24px 28px;
    overflow-y: auto;
  }

  .overview-rail {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 48px;
    padding-top: 10px;
    opacity: 0;
    pointer-events: none;
    transform: translateX(-10px);
    transition:
      opacity 120ms ease,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .overview.collapsed .overview-rail {
    opacity: 1;
    pointer-events: auto;
    transform: translateX(0);
    transition:
      opacity 140ms ease 50ms,
      transform 210ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .rail-label {
    margin: 12px 0 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--muted);
    writing-mode: vertical-rl;
    user-select: none;
  }

  .overview-label {
    margin: 0 0 6px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .overview-count {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 72px;
    line-height: 0.8;
  }

  .overview-count-label {
    margin: 8px 0 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .overview-hint {
    margin: 18px 0 0;
    padding-top: 14px;
    border-top: 1px solid var(--line);
    font-size: 13px;
    line-height: 1.5;
    color: var(--muted);
  }

  .overview-section {
    margin-top: 22px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }

  .overview-format {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 5px 0;
    font-size: 13px;
  }

  .overview-format-count {
    margin-left: auto;
    font-family: var(--f-mono);
    font-size: 11px;
    color: var(--muted);
  }

  .overview-progress {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 7px 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: color 110ms ease;
  }

  .overview-progress:hover {
    color: var(--field);
  }

  .overview-progress-title {
    overflow: hidden;
    font-size: 13px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .overview-progress-value {
    flex: none;
    font-family: var(--f-mono);
    font-size: 10px;
    color: var(--muted);
  }

  .plate {
    position: relative;
    display: flex;
    align-items: flex-end;
    aspect-ratio: 3 / 4;
    margin-bottom: 16px;
    padding: 12px;
    overflow: hidden;
    background: var(--field);
    color: var(--on-field);
  }

  .plate[data-format="pdf"] {
    background: var(--ink);
    color: var(--paper);
  }

  .plate[data-format="markdown"],
  .plate[data-format="txt"] {
    border: 1.5px solid var(--ink);
    background: transparent;
    color: var(--ink);
  }

  .plate-format {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }

  .plate-initial {
    position: absolute;
    top: -8px;
    right: 6px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 120px;
    line-height: 0.8;
    opacity: 0.22;
    user-select: none;
  }

  .detail-title {
    margin: 0 0 16px;
    font-size: 19px;
    font-weight: 600;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
  }

  .facts div {
    display: grid;
    grid-template-columns: 56px minmax(0, 1fr);
    gap: 10px;
    align-items: baseline;
  }

  .facts dt {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .facts dd {
    margin: 0;
    font-size: 13px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .facts dd.mono {
    font-family: var(--f-mono);
    font-size: 11px;
    color: var(--muted);
  }

  .break {
    word-break: break-all;
  }

  .remove-button {
    align-self: flex-start;
    margin-top: 20px;
    padding: 0 0 2px;
    border: 0;
    border-bottom: 1px solid color-mix(in srgb, var(--ink) 25%, transparent);
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color 120ms ease,
      border-color 120ms ease;
  }

  .remove-button:hover {
    border-color: var(--danger);
    color: var(--danger);
  }

  .remove-confirm {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 20px;
    padding: 12px;
    border: 1px solid var(--line);
  }

  .remove-confirm p {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 10px;
    line-height: 1.6;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .remove-actions {
    display: flex;
    gap: 8px;
  }

  .remove-actions button {
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }

  .remove-actions button.danger {
    border-color: var(--danger);
    color: var(--danger);
  }

  .remove-actions button.danger:hover:not(:disabled) {
    background: var(--danger);
    color: var(--paper);
  }

  .remove-actions button.keep:hover:not(:disabled) {
    border-color: var(--ink);
  }

  .remove-actions button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .tile-progress {
    position: absolute;
    bottom: 0;
    left: 0;
    height: 3px;
    background: var(--field);
    transition: width 180ms ease;
  }

  .read-button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    height: 36px;
    margin: 0 0 18px;
    padding: 0 12px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--ink);
    color: var(--paper);
    font-family: var(--f-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 130ms ease,
      border-color 130ms ease,
      color 130ms ease,
      transform 80ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .read-button:hover {
    border-color: var(--field);
    background: var(--field);
    color: var(--on-field);
  }

  .read-button:active {
    transform: scale(0.98);
  }

  /* ---------- Reader ---------- */

  .reader {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
    background: var(--paper);
  }

  .settings-scrim {
    position: fixed;
    inset: 0;
    z-index: 5;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: default;
  }

  .settings-panel {
    position: absolute;
    top: 54px;
    right: clamp(16px, 3vw, 32px);
    z-index: 6;
    width: 248px;
    padding: 14px 16px;
    border: 1.5px solid var(--ink);
    background: var(--paper);
    box-shadow: 0 24px 48px -34px color-mix(in srgb, var(--ink) 60%, transparent);
    animation: preview-in 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .option-row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 14px;
  }

  .option-row:last-child {
    margin-bottom: 0;
  }

  .option-label {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .option-group {
    display: flex;
    align-items: stretch;
    border: 1px solid var(--line);
  }

  .option-group button {
    flex: 1;
    height: 30px;
    padding: 0 8px;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease;
  }

  .option-group button + button {
    border-left: 1px solid var(--line);
  }

  .option-group button:hover:not(:disabled):not(.active) {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }

  .option-group button.active {
    background: var(--ink);
    color: var(--paper);
  }

  .option-group button:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .size-group {
    align-items: center;
  }

  .size-group .option-value {
    flex: 1;
    font-family: var(--f-mono);
    font-size: 11px;
    text-align: center;
    color: var(--muted);
  }

  .step-button.active {
    border-color: var(--ink);
    background: var(--ink);
    color: var(--paper);
  }

  .reader-bar {
    display: flex;
    flex: none;
    align-items: center;
    gap: 16px;
    padding: 10px clamp(16px, 3vw, 32px);
    border-bottom: 1.5px solid var(--ink);
  }

  .reader-back {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 12px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 130ms ease,
      border-color 130ms ease,
      color 130ms ease,
      transform 80ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .reader-back:hover {
    background: var(--ink);
    color: var(--paper);
  }

  .reader-back:active {
    transform: scale(0.96);
  }

  .reader-title {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .reader-name {
    overflow: hidden;
    font-size: 14px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .reader-meta {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .reader-percent {
    flex: none;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    color: var(--muted);
  }

  .reader-scroll {
    flex: 1;
    min-height: 0;
    padding: clamp(24px, 5vh, 56px) clamp(20px, 4vw, 48px) 96px;
    overflow-y: auto;
  }

  .reader-stage {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .epub-host {
    flex: 1;
    min-height: 0;
    padding: 10px clamp(16px, 3vw, 36px) 8px;
  }

  .reader-overlay {
    position: absolute;
    top: 38%;
    left: 50%;
    margin: 0;
    padding: 8px 12px;
    background: color-mix(in srgb, var(--paper) 86%, transparent);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    transform: translate(-50%, -50%);
  }

  .reader-overlay.error {
    color: var(--danger);
  }

  .notes-panel {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 4;
    display: flex;
    flex-direction: column;
    width: min(340px, 88vw);
    border-left: 1.5px solid var(--ink);
    background: var(--paper);
    box-shadow: -24px 0 48px -38px color-mix(in srgb, var(--ink) 70%, transparent);
    animation: notes-in 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  @keyframes notes-in {
    from {
      opacity: 0;
      transform: translateX(18px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .notes-head {
    display: flex;
    flex: none;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 18px 12px;
    border-bottom: 1px solid var(--line);
  }

  .notes-title {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }

  .notes-sub {
    margin: 5px 0 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .notes-empty {
    margin: 0;
    padding: 18px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--muted);
  }

  .notes-empty strong {
    color: var(--ink);
    font-weight: 600;
  }

  .notes-error {
    flex: none;
    margin: 0;
    padding: 10px 18px;
    border-bottom: 1px solid var(--line);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--danger);
  }

  .notes-list {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .note-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 18px;
    border-bottom: 1px solid var(--line);
  }

  .note-jump {
    display: block;
    width: 100%;
    padding: 2px 0 2px 12px;
    border: 0;
    border-left: 3px solid var(--signal);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: Georgia, "Iowan Old Style", "Palatino Linotype", "DejaVu Serif", serif;
    font-size: 13px;
    line-height: 1.5;
    text-align: left;
    cursor: pointer;
    transition: border-color 120ms ease;
  }

  .note-jump:hover {
    border-left-color: var(--field);
  }

  .note-quote {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
  }

  .note-input {
    width: 100%;
    min-height: 56px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: var(--surface);
    color: var(--ink);
    font-family: var(--f-body);
    font-size: 13px;
    line-height: 1.45;
    resize: vertical;
  }

  .note-input::placeholder {
    color: var(--muted);
  }

  .note-input:focus-visible {
    border-color: var(--field);
    outline: 1.5px solid var(--field);
    outline-offset: -1px;
    box-shadow: none;
  }

  .note-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .note-meta {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .note-delete {
    padding: 0 0 1px;
    border: 0;
    border-bottom: 1px solid transparent;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
  }

  .note-delete:hover {
    border-color: var(--danger);
    color: var(--danger);
  }

  .selection-toolbar {
    position: fixed;
    z-index: 20;
    display: flex;
    border: 1.5px solid var(--ink);
    background: var(--ink);
    box-shadow: 0 14px 30px -20px color-mix(in srgb, var(--ink) 80%, transparent);
    transform: translate(-50%, -50%);
    animation: preview-in 120ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .selection-toolbar button {
    display: inline-flex;
    align-items: center;
    height: 32px;
    padding: 0 12px;
    border: 0;
    border-radius: 0;
    background: var(--ink);
    color: var(--paper);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease,
      opacity 120ms ease;
  }

  .selection-toolbar button + button {
    border-left: 1px solid color-mix(in srgb, var(--paper) 25%, transparent);
  }

  .selection-toolbar button:hover:not(:disabled) {
    background: var(--field);
    color: var(--on-field);
  }

  .selection-toolbar button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .pdf-stage {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    width: max-content;
    margin: 0 auto;
  }

  .pdf-scroll {
    display: block;
  }

  .pdf-scroll :global(.pdf-page-shell) {
    position: relative;
    box-sizing: content-box;
    margin: 0 auto 18px;
    overflow: hidden;
    border: 1px solid var(--line);
    background: var(--surface);
    box-shadow: 0 18px 40px -32px color-mix(in srgb, var(--ink) 70%, transparent);
  }

  .pdf-scroll :global(.pdf-page-shell canvas) {
    display: block;
    width: 100%;
    height: 100%;
    background: #fff;
  }

  .page-controls,
  .zoom-controls {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }

  .zoom-value {
    min-width: 72px;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-align: center;
    white-space: nowrap;
    color: var(--muted);
  }

  .step-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-size: 13px;
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease,
      border-color 120ms ease,
      opacity 120ms ease,
      transform 80ms ease;
  }

  .step-button:hover:not(:disabled) {
    border-color: var(--ink);
    background: var(--ink);
    color: var(--paper);
  }

  .step-button:active:not(:disabled) {
    transform: scale(0.93);
  }

  .step-button:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .page-count {
    min-width: 64px;
    font-family: var(--f-mono);
    font-size: 11px;
    text-align: center;
    color: var(--muted);
  }

  .prose {
    max-width: 680px;
    margin: 0 auto;
    font-size: 18px;
    line-height: 1.72;
    overflow-wrap: break-word;
  }

  .prose :global(h1) {
    margin: 0 0 24px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(38px, 5vw, 56px);
    line-height: 0.9;
    letter-spacing: 0.005em;
    text-transform: uppercase;
  }

  .prose :global(h2) {
    margin: 40px 0 12px;
    font-size: 24px;
    font-weight: 600;
    line-height: 1.25;
    letter-spacing: -0.01em;
  }

  .prose :global(h3) {
    margin: 28px 0 8px;
    font-size: 19px;
    font-weight: 600;
  }

  .prose :global(p) {
    margin: 0 0 1.1em;
  }

  .prose :global(a) {
    color: var(--field);
    text-underline-offset: 3px;
  }

  .prose :global(strong) {
    font-weight: 600;
  }

  .prose :global(code) {
    padding: 1px 5px;
    border: 1px solid var(--line);
    background: var(--surface);
    font-family: var(--f-mono);
    font-size: 0.82em;
  }

  .prose :global(pre) {
    margin: 1.4em 0;
    padding: 14px 16px;
    overflow-x: auto;
    border: 1px solid var(--line);
    background: var(--surface);
    font-family: var(--f-mono);
    font-size: 12.5px;
    line-height: 1.6;
  }

  .prose :global(pre code) {
    padding: 0;
    border: 0;
    background: none;
    font-size: inherit;
  }

  .prose :global(blockquote) {
    margin: 1.4em 0;
    padding: 2px 0 2px 18px;
    border-left: 3px solid var(--field);
    color: var(--muted);
  }

  .prose :global(ul),
  .prose :global(ol) {
    margin: 0 0 1.1em;
    padding-left: 1.4em;
  }

  .prose :global(li) {
    margin: 0.3em 0;
  }

  .prose :global(hr) {
    margin: 2.4em 0;
    border: 0;
    border-top: 1.5px solid var(--ink);
  }

  .prose :global(table) {
    width: 100%;
    margin: 1.4em 0;
    border-collapse: collapse;
    font-size: 15px;
  }

  .prose :global(th),
  .prose :global(td) {
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }

  .prose :global(th) {
    border-bottom: 1.5px solid var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    font-weight: 400;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .prose :global(img) {
    max-width: 100%;
    height: auto;
  }

  .plain-text {
    white-space: pre-wrap;
  }

  .reader-scroll.paged-text {
    display: flex;
    flex-direction: column;
    padding-bottom: 28px;
    overflow: hidden;
  }

  .text-paged {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .text-columns {
    height: 100%;
    max-width: none;
    margin: 0;
    column-fill: auto;
    will-change: transform;
  }

  .edit-button {
    display: inline-flex;
    flex: none;
    align-items: center;
    height: 32px;
    padding: 0 12px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background 130ms ease,
      color 130ms ease,
      border-color 130ms ease,
      transform 80ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .edit-button:hover:not(:disabled) {
    background: var(--ink);
    color: var(--paper);
  }

  .edit-button:active:not(:disabled) {
    transform: scale(0.96);
  }

  .edit-button.primary {
    background: var(--ink);
    color: var(--paper);
  }

  .edit-button.primary:hover:not(:disabled) {
    border-color: var(--field);
    background: var(--field);
    color: var(--on-field);
  }

  .edit-button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .editor-wrap {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 920px;
    margin: 0 auto;
  }

  .editor-error {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--danger);
  }

  .md-editor {
    width: 100%;
    min-height: calc(100dvh - 210px);
    padding: 18px 20px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--surface);
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 13px;
    line-height: 1.7;
    resize: vertical;
    tab-size: 2;
  }

  .md-editor:focus-visible {
    outline: 2px solid var(--field);
    outline-offset: -1px;
    box-shadow: none;
  }

  .reader-progress {
    flex: none;
    height: 2px;
    background: color-mix(in srgb, var(--ink) 10%, transparent);
  }

  .reader-progress span {
    display: block;
    height: 100%;
    background: var(--field);
    transition: width 140ms linear;
  }

  /* ---------- Transient message strip ---------- */

  .messagebar {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px clamp(16px, 2.4vw, 28px);
    border-top: 1.5px solid var(--ink);
    font-family: var(--f-body);
    font-size: 12px;
    line-height: 1.45;
  }

  .messagebar.error {
    border-top-color: var(--danger);
    color: var(--danger);
  }

  .message-text {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    margin-top: 5px;
    background: var(--field);
  }

  .dot.error {
    background: var(--danger);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .swatch {
    display: inline-block;
    flex: none;
    width: 8px;
    height: 8px;
    background: var(--field);
  }

  .swatch[data-format="pdf"] {
    background: var(--ink);
  }

  .swatch[data-format="markdown"],
  .swatch[data-format="txt"] {
    border: 1px solid var(--ink);
    background: transparent;
  }

  /* ---------- Responsive ---------- */

  @media (max-width: 1040px) {
    .overview {
      display: none;
    }

    .search input {
      width: 140px;
    }
  }

  @media (max-width: 820px) {
    .columns,
    .row {
      grid-template-columns: 40px minmax(0, 1fr) 84px;
    }

    .columns span:nth-child(4),
    .columns span:nth-child(5),
    .row .size,
    .row .added {
      display: none;
    }

    .view-count {
      display: none;
    }
  }

  @media (max-width: 760px) {
    .sidebar {
      display: none;
    }

    .topbar {
      flex-wrap: wrap;
      gap: 10px;
      padding: 10px 14px;
    }

    .topbar-left {
      width: 100%;
    }

    .view-title {
      font-size: 26px;
    }

    .controls {
      flex: 1 1 100%;
      justify-content: flex-start;
      gap: 8px;
    }

    .view-button {
      width: 38px;
      height: 36px;
    }

    .search {
      flex: 1 1 120px;
      min-width: 0;
    }

    .search input {
      width: 100%;
      height: 36px;
    }

    .sort select {
      height: 36px;
    }

    .sync-button,
    .action {
      height: 36px;
    }

    .empty {
      grid-template-columns: 1fr;
      align-content: start;
      gap: 18px;
      padding: 18px 16px 36px;
    }

    .empty h2 {
      margin-bottom: 12px;
      font-size: 44px;
      line-height: 0.9;
    }

    .lede {
      font-size: 15px;
    }

    .field-card {
      min-height: 0;
      gap: 18px;
      padding: 18px;
    }

    .field-formats {
      font-size: 44px;
    }

    /* Reader controls need to wrap on a phone: title row, then controls. */
    .reader-bar {
      flex-wrap: wrap;
      gap: 6px 8px;
      padding: 8px 10px;
    }

    .reader-title {
      flex: 1 1 120px;
    }

    .reader-meta {
      display: none;
    }

    .reader-back,
    .edit-button {
      height: 34px;
      padding: 0 10px;
    }

    .step-button {
      width: 34px;
      height: 34px;
    }

    .zoom-value {
      min-width: 58px;
    }

    .reader-percent {
      display: none;
    }

    .notes-panel {
      width: min(340px, 100vw);
    }

    .messagebar {
      font-size: 9px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress span {
      width: 100%;
      animation: none;
      opacity: 0.5;
    }

    .skeleton,
    .tile-cover img,
    .plate img {
      animation: none;
    }
  }

  /* ---------- Pass A: stage crossfade ---------- */

  .stage {
    display: grid;
    height: 100vh;
    height: 100dvh;
  }

  .stage > .reader,
  .stage > .shell {
    grid-area: 1 / 1;
    min-height: 0;
  }

  /* ---------- Pass A: mobile filter chips ---------- */

  .filter-chips {
    display: none;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    height: 36px;
    padding: 0 12px;
    border: 1px solid var(--ink);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background 120ms ease,
      color 120ms ease;
  }

  .chip.active {
    background: var(--ink);
    color: var(--paper);
  }

  .chip-count {
    opacity: 0.6;
  }

  /* ---------- Pass A: continue-reading shelf ---------- */

  .continue-shelf {
    margin: 0 0 22px;
  }

  .continue-label {
    margin: 0 0 10px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .continue-row {
    display: flex;
    gap: 12px;
    overflow-x: auto;
    padding-bottom: 6px;
    scrollbar-width: thin;
  }

  .continue-card {
    display: flex;
    align-items: stretch;
    gap: 12px;
    flex: 0 0 auto;
    width: min(320px, 80vw);
    padding: 10px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--surface);
    text-align: left;
    cursor: pointer;
    transition:
      border-color 130ms ease,
      box-shadow 130ms ease,
      transform 90ms ease;
  }

  .continue-card:hover {
    border-color: var(--field);
    box-shadow: 0 16px 30px -26px color-mix(in srgb, var(--ink) 65%, transparent);
  }

  .continue-card:active {
    transform: scale(0.99);
  }

  .continue-cover {
    position: relative;
    flex: none;
    width: 60px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border: 1px solid var(--line);
    background: var(--surface);
  }

  .continue-cover[data-format="epub"] {
    border-color: transparent;
    background: var(--field);
    color: var(--on-field);
  }

  .continue-cover[data-format="pdf"] {
    border-color: transparent;
    background: var(--ink);
    color: var(--paper);
  }

  .continue-cover img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .continue-cover .tile-initial {
    font-size: 40px;
    top: -2px;
    right: 2px;
  }

  .continue-info {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: center;
    gap: 7px;
    min-width: 0;
  }

  .continue-title {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    font-family: var(--f-display);
    font-weight: 700;
    font-size: 21px;
    line-height: 0.95;
    letter-spacing: 0.01em;
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }

  .continue-progress {
    height: 3px;
    background: color-mix(in srgb, var(--ink) 12%, transparent);
  }

  .continue-progress span {
    display: block;
    height: 100%;
    background: var(--field);
  }

  .continue-meta {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  /* ---------- Pass A: book-plate sheet ---------- */

  .book-scrim {
    position: fixed;
    inset: 0;
    z-index: 40;
    padding: 0;
    border: 0;
    background: color-mix(in srgb, var(--ink) 34%, transparent);
    cursor: default;
    animation: sync-scrim-in 140ms ease;
  }

  .book-sheet {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: 41;
    width: min(440px, 92vw);
    max-height: 86dvh;
    overflow-y: auto;
    padding: 20px 22px 22px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--paper);
    box-shadow: 0 32px 64px -36px color-mix(in srgb, var(--ink) 70%, transparent);
    transform: translate(-50%, -50%);
    animation: preview-in 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .book-sheet-head {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    margin-bottom: 16px;
  }

  .book-sheet .plate {
    flex: none;
    width: 96px;
    margin: 0;
    padding: 8px;
  }

  .book-sheet .plate-initial {
    font-size: 56px;
    top: -4px;
    right: 4px;
  }

  .book-sheet-id {
    flex: 1;
    min-width: 0;
  }

  .book-sheet .detail-title {
    margin: 0 0 6px;
    font-size: 18px;
  }

  .book-sheet-meta {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .book-sheet .read-button {
    margin: 0 0 16px;
  }

  .book-sheet .remove-button,
  .book-sheet .remove-confirm {
    margin-top: 16px;
  }

  /* ---------- Pass A: mobile import stamp ---------- */

  .import-stamp {
    display: none;
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 10;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    width: 56px;
    height: 56px;
    padding: 0;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--field);
    color: var(--on-field);
    cursor: pointer;
    box-shadow: 0 14px 30px -20px color-mix(in srgb, var(--ink) 80%, transparent);
    transition:
      transform 90ms ease,
      background 130ms ease;
  }

  .import-stamp:active:not(:disabled) {
    transform: scale(0.94);
  }

  .import-stamp:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .stamp-plus {
    font-size: 22px;
    line-height: 1;
  }

  .stamp-label {
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }

  /* ---------- Pass A: notes scrim + loading skeleton lines ---------- */

  .notes-scrim {
    display: none;
  }

  .skeleton-line {
    display: block;
    width: 100%;
    height: 12px;
    background: linear-gradient(
      100deg,
      color-mix(in srgb, var(--ink) 5%, transparent) 30%,
      color-mix(in srgb, var(--ink) 11%, transparent) 45%,
      color-mix(in srgb, var(--ink) 5%, transparent) 60%
    );
    background-size: 220% 100%;
    animation: shimmer 1.05s linear infinite;
  }

  .skeleton-line.short {
    width: 60%;
  }

  .tile-skeleton {
    cursor: default;
  }

  /* ---------- Pass A: tabular figures ---------- */

  .nav-count,
  .view-count,
  .page-count,
  .reader-percent,
  .zoom-value,
  .overview-count,
  .overview-progress-value,
  .overview-format-count,
  .tile-meta,
  .chip-count,
  .continue-meta,
  .facts dd,
  .sync-facts dd {
    font-variant-numeric: tabular-nums;
  }

  @keyframes sheet-up {
    from {
      opacity: 0;
      transform: translateY(24px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  /* ---------- Pass A: phone layout ---------- */

  @media (max-width: 760px) {
    .gallery {
      grid-template-columns: repeat(3, 1fr);
      gap: 16px 12px;
    }

    .tile-meta {
      display: none;
    }

    .tile-title {
      font-size: 12px;
    }

    .gallery-pane {
      padding: 14px 14px 96px;
    }

    .list-pane {
      padding: 0 14px 96px;
    }

    .row {
      min-height: 56px;
      padding: 14px 0;
    }

    .controls {
      flex-wrap: nowrap;
      overflow-x: auto;
      justify-content: flex-start;
      gap: 8px;
      padding-bottom: 4px;
      scrollbar-width: thin;
    }

    .controls > * {
      flex: 0 0 auto;
    }

    .filter-chips {
      display: inline-flex;
      gap: 6px;
      order: 0;
    }

    .search {
      order: 1;
      flex: 0 0 150px;
    }

    .view-switch {
      order: 2;
    }

    .sort {
      order: 3;
    }

    .sync-button {
      order: 4;
    }

    .controls .action {
      display: none;
    }

    .import-stamp {
      display: flex;
    }

    .sync-dialog,
    .settings-panel,
    .notes-panel,
    .book-sheet {
      position: fixed;
      top: auto;
      right: 0;
      bottom: 0;
      left: 0;
      width: 100%;
      max-height: 82dvh;
      overflow-y: auto;
      transform: none;
      border: 0;
      border-top: 1.5px solid var(--ink);
      border-radius: 0;
      animation: sheet-up 220ms cubic-bezier(0.32, 0.72, 0, 1);
    }

    .sync-dialog::before,
    .settings-panel::before,
    .notes-panel::before,
    .book-sheet::before {
      content: "";
      display: block;
      width: 36px;
      height: 4px;
      margin: 0 auto 14px;
      background: var(--ink);
    }

    .settings-scrim {
      background: color-mix(in srgb, var(--ink) 34%, transparent);
    }

    .notes-scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 3;
      padding: 0;
      border: 0;
      background: color-mix(in srgb, var(--ink) 34%, transparent);
      cursor: default;
      animation: sync-scrim-in 140ms ease;
    }

    .continue-card {
      width: min(300px, 82vw);
    }

    .tile-format,
    .note-meta,
    .note-delete,
    .tagline,
    .rail-label {
      font-size: 11px;
    }
  }

  /* ---------- Pass A: touch targets ---------- */

  @media (pointer: coarse) {
    .step-button {
      width: 44px;
      height: 44px;
    }

    .view-button {
      width: 44px;
      height: 44px;
    }

    .option-group button {
      height: 44px;
    }

    .nav-item {
      min-height: 44px;
      padding: 12px 8px;
    }

    .rail-item {
      width: 44px;
      height: 44px;
    }

    .brand-toggle,
    .overview-collapse,
    .overview-expand {
      width: 44px;
      height: 44px;
    }

    .action,
    .read-button,
    .reader-back,
    .edit-button,
    .sync-button {
      height: 44px;
    }

    .sync-actions button,
    .remove-actions button {
      height: 44px;
    }

    .selection-toolbar button {
      height: 44px;
    }

    .search input,
    .sort select {
      height: 44px;
    }

    .chip {
      height: 44px;
    }

    .overview-progress {
      min-height: 44px;
    }

    .note-delete,
    .remove-button,
    .text-action {
      display: inline-flex;
      align-items: center;
      min-height: 44px;
    }
  }
</style>
