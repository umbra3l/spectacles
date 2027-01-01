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
  import {
    bookmarkLabel,
    bookmarkMatches,
    bookmarkPercent,
    parseBookmarkPosition,
    type Bookmark,
  } from "$lib/bookmarks";
  import {
    buildCollectionTree,
    collectionBookHashes,
    collectionChildren,
    collectionDescendantIds,
    collectionPath,
    flattenCollectionTree,
    type Collection,
    type CollectionBook,
    type FlatCollection,
  } from "$lib/collections";
  import { formatAdded, formatBytes, formatFormat, formatName, titleFromPath } from "$lib/format";
  import { ICONS, type IconName } from "$lib/icons";
  import {
    activeAncestors,
    adjacentLinearSection,
    clampPage,
    epubSectionLabel,
    flattenEpubToc,
    flattenPdfOutline,
    percentToPage,
    resolvePdfDestination,
    textColumnPage,
    tocNeighbors,
    type EpubSpineSection,
    type EpubTocItem,
    type EpubTocRow,
    type NavigationRow,
  } from "$lib/navigation";
  import { canHavePreview, ensurePreview, previews } from "$lib/previews.svelte";
  import {
    DEFAULT_READER_OPTIONS,
    PDF_CSS_UNITS_PER_POINT,
    PDF_ZOOM_MAX,
    PDF_ZOOM_MIN,
    classifyPagedGesture,
    effectiveEpubColumns,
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
    isCloudOnly,
    sortBooks,
    sortContinueReading,
    type FormatFilter,
    type LibraryBook,
    type ReadingProgress,
    type SortMode,
  } from "$lib/library";
  import {
    isAndroid,
    isInteractiveTarget,
    isNativeMenuTarget,
    isTouchLayout,
  } from "$lib/platform";
  import {
    allSelected,
    pruneHashes,
    shareableHashes,
    toggleAllHashes,
    toggleHashed,
  } from "$lib/selection";
  import {
    SEARCH_MIN_QUERY,
    SEARCH_RESULT_CAP,
    buildTextSearchResults,
    epubResultsFromSubitems,
    epubScanProgress,
    isSearchableQuery,
    normalizeSearchQuery,
    pdfItemsToText,
    pdfPageResults,
    type BookSearchResult,
    type SearchPhase,
  } from "$lib/search";
  import { applyTheme, parseTheme, resolveTheme, THEME_KEY, type ThemeMode } from "$lib/theme";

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
    booksListed?: number;
    booksRemoved: number;
  }

  type EpubSearchEvent = {
    progress?: unknown;
    label?: unknown;
    subitems?: unknown;
  };
  type EpubSearchIterator = AsyncGenerator<EpubSearchEvent | "done", void, unknown>;

  interface FoliateView extends HTMLElement {
    open(source: File): Promise<void>;
    init(options?: {
      lastLocation?: string | { fraction: number };
      showTextStart?: boolean;
    }): Promise<void>;
    prev(distance?: number): Promise<void>;
    next(distance?: number): Promise<void>;
    close(): void;
    goTo?(target: string | { fraction: number }): Promise<unknown>;
    goToFraction?(fraction: number): Promise<void>;
    getCFI?(index: number, range: Range): string;
    addAnnotation?(annotation: { value: string }, remove?: boolean): Promise<unknown>;
    deleteAnnotation?(annotation: { value: string }): Promise<unknown>;
    search?(options: { query: string }): EpubSearchIterator;
    clearSearch?(): void;
    lastLocation?: { tocItem?: { id?: unknown } | null } | null;
    book?: {
      transformTarget?: EventTarget;
      toc?: readonly EpubTocItem[];
      sections?: readonly EpubSpineSection[];
    };
    renderer?: {
      setStyles(styles: string): void;
      setAttribute?(name: string, value: string): void;
      addEventListener?(type: string, listener: EventListener): void;
      removeEventListener?(type: string, listener: EventListener): void;
      // Scrolled mode scrolls the paginator's own container, not the iframe document.
      readonly start?: number;
      readonly end?: number;
      readonly viewSize?: number;
      readonly size?: number;
      readonly page?: number;
      readonly pages?: number;
      goTo?(target: { index: number; anchor?: () => number }): Promise<void>;
      getContents?(): Array<{
        doc?: Document;
        index?: number;
        overlayer?: { hitTest?: (point: { x: number; y: number }) => [] | [string, Range] };
      }>;
    };
  }

  interface EpubTransitionSide {
    label: string;
    source: string;
  }

  interface EpubTransitionState {
    direction: "forward" | "back";
    from: number;
    to: number;
    previous: EpubTransitionSide;
    current: EpubTransitionSide;
  }

  interface TransitionPress {
    x: number;
    y: number;
    t: number;
    pointerId: number;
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

  interface CollectionDialogState {
    mode: "create" | "rename";
    id: string | null;
    parentId: string | null;
    error: string | null;
    busy: boolean;
  }

  const FORMAT_ORDER: LibraryBook["format"][] = ["epub", "pdf", "markdown", "txt"];
  const SIDEBAR_KEY = "spectacles.sidebar-collapsed";
  const OVERVIEW_KEY = "spectacles.overview-collapsed";
  const VIEW_KEY = "spectacles.view";
  const READER_OPTIONS_KEY = "spectacles.reader";
  const isAndroidDevice = isAndroid();

  let books = $state<LibraryBook[]>([]);
  let loading = $state(true);
  let importing = $state(false);
  let removing = $state<string | null>(null);
  let confirmRemove = $state<string | null>(null);
  let selecting = $state(false);
  let selectedHashes = $state<string[]>([]);
  let confirmBulkDelete = $state(false);
  let bulkBusy = $state(false);
  let sharingSelected = $state(false);
  let sharingBook = $state<string | null>(null);
  let shareError = $state<string | null>(null);
  let error = $state<string | null>(null);
  let status = $state<string | null>(null);

  let query = $state("");
  let formatFilter = $state<FormatFilter>("all");
  let sortMode = $state<SortMode>("newest");
  let selectedHash = $state<string | null>(null);
  let sheetBook = $state<LibraryBook | null>(null);
  let bookMenu = $state<{ book: LibraryBook; x: number; y: number; touch: boolean } | null>(null);
  let bookMenuEl = $state<HTMLDivElement | null>(null);
  let highlightMenu = $state<{ annotation: Annotation; x: number; y: number; touch: boolean } | null>(null);
  let highlightMenuEl = $state<HTMLDivElement | null>(null);
  let readerMenu = $state<{ x: number; y: number; touch: boolean; hasSelection: boolean } | null>(null);
  let readerMenuEl = $state<HTMLDivElement | null>(null);
  let readerNotice = $state<string | null>(null);
  let readerNoticeTimer: ReturnType<typeof setTimeout> | undefined;
  let downloadingHashes = $state<Record<string, boolean>>({});
  let downloadError = $state<{ hash: string; message: string } | null>(null);
  let sidebarCollapsed = $state(false);
  let overviewCollapsed = $state(false);
  let view = $state<ViewMode>("gallery");
  let navSection = $state<"library" | "continue" | "collections">("library");
  let settingsSheetOpen = $state(false);
  let mobileSearchOpen = $state(false);
  let collections = $state<Collection[]>([]);
  let collectionBooks = $state<CollectionBook[]>([]);
  let activeCollectionId = $state<string | null>(null);
  let expandedCollections = $state<Record<string, boolean>>({});
  let collectionMenu = $state<{ collection: Collection; x: number; y: number } | null>(null);
  let collectionMenuEl = $state<HTMLDivElement | null>(null);
  let collectionDialog = $state<CollectionDialogState | null>(null);
  // The folder-name field binds to its own reactive state instead of a `{@const}` snapshot.
  let collectionDialogName = $state("");
  let collectionInputEl = $state<HTMLInputElement | null>(null);
  let deleteCollectionTarget = $state<Collection | null>(null);
  let deletingCollection = $state(false);
  let addToCollection = $state<LibraryBook | null>(null);
  let addToCollectionError = $state<string | null>(null);
  let collectionMembershipBusy = $state<string | null>(null);

  let themeMode = $state<ThemeMode>("auto");
  let systemDark = $state(false);
  let progress = $state<Record<string, number>>({});
  let progressUpdatedAt = $state<Record<string, number>>({});
  let viewportWidth = $state(typeof window === "undefined" ? 1200 : window.innerWidth);
  let reading = $state<LibraryBook | null>(null);
  let annotations = $state<Annotation[]>([]);
  let notesOpen = $state(false);
  let annotationError = $state<string | null>(null);
  let savingAnnotation = $state(false);
  let bookmarks = $state<Bookmark[]>([]);
  let bookmarksLoading = $state(false);
  let bookmarksOpen = $state(false);
  let bookmarkError = $state<string | null>(null);
  let bookmarkBusy = $state(false);
  let bookmarkErrorTimer: ReturnType<typeof setTimeout> | undefined;
  let navigationOpen = $state(false);
  let navigationLoading = $state(false);
  let navigationBusy = $state(false);
  let navigationError = $state<string | null>(null);
  let navigationRows = $state<NavigationRow[]>([]);
  let epubTocRows = $state<EpubTocRow[]>([]);
  let expandedNavigationIds = $state<Record<string, boolean>>({});
  let activeEpubTocId = $state<number | null>(null);
  let navPageInput = $state("");
  let navPercentInput = $state("");
  let navigationCloseEl = $state<HTMLButtonElement | undefined>();
  let searchOpen = $state(false);
  let searchQuery = $state("");
  let searchPhase = $state<SearchPhase>("idle");
  let searchResults = $state<BookSearchResult[]>([]);
  let searchSelectedIndex = $state(-1);
  let searchProgress = $state<{ done: number; total: number } | null>(null);
  let searchTruncated = $state(false);
  let searchCancelled = $state(false);
  let searchError = $state<string | null>(null);
  let searchInputEl = $state<HTMLInputElement | undefined>();
  let searchListEl = $state<HTMLUListElement | undefined>();
  let searchCloseEl = $state<HTMLButtonElement | undefined>();
  let searchReturnFocus: HTMLElement | null = null;
  let searchDebounce: ReturnType<typeof setTimeout> | undefined;
  let searchGeneration = 0;
  let searchCommittedQuery = $state("");
  let activeSearchIterator: EpubSearchIterator | null = null;
  let epubSearchSettled: Promise<void> = Promise.resolve();
  let navigationGeneration = 0;
  let navigationReturnFocus: HTMLElement | null = null;
  // Raw pdf.js destinations and heading elements stay out of reactive state.
  let pdfOutlineDestinations = new Map<string, unknown>();
  let headingTargets: HTMLElement[] = [];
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
  let lastCfi = $state("");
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

  // Immersive touch chrome (phone layout only; desktop keeps persistent bars).
  let chromeHidden = $state(false);
  let chromeTimer: ReturnType<typeof setTimeout> | undefined;
  let lastScrollTop = 0;
  let scrubbing = $state(false);
  let scrubRatio = $state(0);
  let unlistenBack: (() => void) | undefined;
  let searchEl: HTMLInputElement | undefined = $state();

  interface ReaderGesture {
    x: number;
    y: number;
    t: number;
    target: EventTarget | null;
    rect: () => { left: number; width: number };
    selection: () => Selection | null;
    boundary: HTMLElement | null;
  }
  let gesture: ReaderGesture | null = null;
  interface HighlightTap {
    x: number;
    y: number;
    t: number;
    pointerId: number;
    pointerType: string;
    selection: () => Selection | null;
    resolve: (event: PointerEvent) => { annotation: Annotation; x: number; y: number } | null;
  }
  let highlightTap: HighlightTap | null = null;
  let epubGestureCleanups: Array<() => void> = [];
  let epubLastScroll = 0;
  let appliedEpubColumns: 1 | 2 = 2;
  // -1 until the current section reports a scroll event; keeps the first event after a switch as a baseline.
  let epubLastRendererStart = -1;
  let epubSettleUntil = 0;
  let epubTransitionWheelUnlockAt = 0;
  let epubTransition = $state<EpubTransitionState | null>(null);
  let epubTransitionEl = $state<HTMLDivElement | null>(null);
  let transitionPress: TransitionPress | null = null;
  let wheelTurnLockedUntil = 0;

  async function refresh() {
    books = await invoke<LibraryBook[]>("list_books");
    await loadCollections();
  }

  async function loadCollections() {
    try {
      const [list, memberships] = await Promise.all([
        invoke<Collection[]>("list_collections"),
        invoke<CollectionBook[]>("list_collection_books"),
      ]);
      collections = list;
      collectionBooks = memberships;
    } catch (cause) {
      // Folders are an add-on: a failure here must not take the whole library down.
      error = `Could not load collections: ${String(cause)}`;
    }
  }

  async function reloadCollectionBooks() {
    try {
      collectionBooks = await invoke<CollectionBook[]>("list_collection_books");
    } catch (cause) {
      error = `Could not refresh collections: ${String(cause)}`;
    }
  }

  async function loadProgress() {
    const entries = await invoke<ProgressEntry[]>("list_progress");
    const next: Record<string, number> = {};
    const stamps: Record<string, number> = {};
    for (const entry of entries) {
      next[entry.hash] = entry.percent;
      stamps[entry.hash] = entry.updatedAt;
    }
    progress = next;
    progressUpdatedAt = stamps;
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
    if (reading?.hash) {
      void loadAnnotations(reading.hash);
      void loadBookmarks(reading.hash, false);
    }
    if (syncOpen) {
      const parts: string[] = [];
      if (summary.pushed) parts.push(`${summary.pushed} sent`);
      if (summary.pulled) parts.push(`${summary.pulled} received`);
      const bookPart = (count: number, verb: string) =>
        `${count} ${count === 1 ? "book" : "books"} ${verb}`;
      if (summary.booksUploaded) parts.push(bookPart(summary.booksUploaded, "uploaded"));
      if (summary.booksDownloaded) parts.push(bookPart(summary.booksDownloaded, "downloaded"));
      if (summary.booksListed) parts.push(`${summary.booksListed} available to download`);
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

  function onWindowOnline() {
    if (syncInfo?.configured && !syncInFlight && !syncOpen) scheduleSync(600);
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
      syncMessage = "Signed out. Your books, progress and notes stay on this device.";
    } catch (cause) {
      syncError = String(cause);
    } finally {
      syncBusy = false;
    }
  }

  function setTheme(mode: ThemeMode) {
    themeMode = mode;
    applyTheme(mode);
    try {
      localStorage.setItem(THEME_KEY, mode);
    } catch {
      // ignore persistence failures
    }
    if (reading?.format === "epub") scheduleEpubReload();
  }

  function onSystemThemeChange(event: MediaQueryListEvent) {
    systemDark = event.matches;
    if (reading?.format === "epub" && themeMode === "auto") scheduleEpubReload();
  }

  onMount(async () => {
    window.addEventListener("resize", onWindowResize);
    window.addEventListener("focus", onWindowFocus);
    window.addEventListener("pagehide", flushPendingSave);
    window.addEventListener("pointerup", onWindowPointerUp);
    window.addEventListener("online", onWindowOnline);
    document.addEventListener("visibilitychange", onVisibilityChange);
    viewportWidth = window.innerWidth;
    const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
    systemDark = darkQuery.matches;
    darkQuery.addEventListener("change", onSystemThemeChange);
    try {
      themeMode = parseTheme(localStorage.getItem(THEME_KEY));
      applyTheme(themeMode);
    } catch {
      // keep auto
    }
    // Android hardware back (Kotlin emitter lives in a parallel lane). Guarded so
    // browser dev / headless without Tauri IPC simply has no back event source.
    void (async () => {
      try {
        const { listen } = await import("@tauri-apps/api/event");
        unlistenBack = await listen("spectacles-back", () => {
          if (!handleBack()) void invoke("exit_app").catch(() => {});
        });
      } catch {
        // No Tauri event bridge available; Esc still works.
      }
    })();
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
      error = `Could not load your library: ${String(cause)}`;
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
    flushPendingSave();
    window.removeEventListener("resize", onWindowResize);
    window.removeEventListener("focus", onWindowFocus);
    window.removeEventListener("pagehide", flushPendingSave);
    window.removeEventListener("pointerup", onWindowPointerUp);
    window.removeEventListener("online", onWindowOnline);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    window
      .matchMedia("(prefers-color-scheme: dark)")
      .removeEventListener("change", onSystemThemeChange);
    unlistenBack?.();
    clearTimeout(statusTimer);
    clearTimeout(saveTimer);
    clearTimeout(chromeTimer);
    clearTimeout(resizeTimer);
    clearTimeout(epubReloadTimer);
    clearTimeout(bookmarkErrorTimer);
    clearTimeout(readerNoticeTimer);
    cancelReaderPress();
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
    highlightMenu = null;
    if (patch.mode !== undefined && patch.mode !== previous.mode) resetNavigation();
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
    highlightMenu = null;
    resetNavigation();
    resetSearch();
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
        collectionBooks = collectionBooks.map((entry) =>
          entry.hash === oldHash ? { ...entry, hash: newHash } : entry,
        );
        if (oldHash in progress) {
          progress[newHash] = progress[oldHash];
          delete progress[oldHash];
        }
        if (oldHash in progressUpdatedAt) {
          progressUpdatedAt[newHash] = progressUpdatedAt[oldHash];
          delete progressUpdatedAt[oldHash];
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
      resetNavigation();
      resetSearch();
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

  function setBookmarkError(message: string | null) {
    clearTimeout(bookmarkErrorTimer);
    bookmarkError = message;
    if (message) {
      bookmarkErrorTimer = setTimeout(() => {
        bookmarkError = null;
      }, 6000);
    }
  }

  async function loadBookmarks(hash: string, showLoading = true) {
    if (showLoading) bookmarksLoading = true;
    try {
      const list = await invoke<Bookmark[]>("list_bookmarks", { hash });
      if (reading?.hash === hash) bookmarks = list;
    } catch (cause) {
      if (reading?.hash === hash) setBookmarkError(`Could not load bookmarks: ${String(cause)}`);
    } finally {
      if (showLoading && reading?.hash === hash) bookmarksLoading = false;
    }
  }

  async function toggleBookmark() {
    if (!reading || readerLoading || editing || bookmarkBusy) return;
    if (currentBookmark) {
      await removeBookmark(currentBookmark);
      return;
    }
    const book = reading;
    bookmarkBusy = true;
    setBookmarkError(null);
    try {
      const locator = currentLocator();
      const created = await invoke<Bookmark>("add_bookmark", {
        hash: book.hash,
        locator,
        label: bookmarkLabel(locator),
      });
      if (reading?.hash === book.hash) {
        bookmarks = [created, ...bookmarks];
        await loadBookmarks(book.hash, false);
      }
      scheduleSync(800);
    } catch (cause) {
      setBookmarkError(`Could not add bookmark: ${String(cause)}`);
    } finally {
      bookmarkBusy = false;
    }
  }

  async function removeBookmark(bookmark: Bookmark) {
    if (bookmarkBusy) return;
    bookmarkBusy = true;
    setBookmarkError(null);
    try {
      await invoke<boolean>("delete_bookmark", { id: bookmark.id });
      bookmarks = bookmarks.filter((item) => item.id !== bookmark.id);
      if (reading?.hash === bookmark.hash) await loadBookmarks(bookmark.hash, false);
      scheduleSync(800);
    } catch (cause) {
      setBookmarkError(`Could not delete bookmark: ${String(cause)}`);
    } finally {
      bookmarkBusy = false;
    }
  }

  async function jumpToBookmark(bookmark: Bookmark) {
    if (!reading || reading.hash !== bookmark.hash) return;
    const position = parseBookmarkPosition(bookmark.locator);
    if (!position) return;
    const behavior: ScrollBehavior = prefersReducedMotion.current ? "auto" : "smooth";
    if (reading.format === "pdf") {
      if (position.page === null) return;
      if (readerOptions.mode === "scroll") scrollToPdfPage(position.page, behavior);
      else await goToPdfPage(position.page);
    } else if (reading.format === "epub") {
      if (position.cfi && epubView?.goTo) {
        beginEpubDirectJump();
        await epubView.goTo(position.cfi);
      } else if (position.fraction !== null) {
        beginEpubDirectJump();
        await epubView?.goToFraction?.(position.fraction);
      } else return;
    } else {
      const ratio =
        position.kind === "page" && position.page !== null && position.total
          ? position.page / position.total
          : (position.fraction ?? 0);
      if (readerOptions.mode === "paged") {
        textPageTo(Math.min(textPages, Math.max(1, Math.round(ratio * textPages))));
      } else if (readerEl) {
        const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
        readerEl.scrollTo({ top: max * ratio, behavior });
      }
    }
    bookmarksOpen = false;
    pokeChrome();
  }

  // ---------- Contents / navigation ----------

  function resetNavigation() {
    navigationGeneration += 1;
    navigationOpen = false;
    navigationLoading = false;
    navigationBusy = false;
    navigationError = null;
    navigationRows = [];
    epubTocRows = [];
    expandedNavigationIds = {};
    activeEpubTocId = null;
    navPageInput = "";
    navPercentInput = "";
    navigationReturnFocus = null;
    pdfOutlineDestinations = new Map();
    headingTargets = [];
  }

  function closeNavigation(restoreFocus = true) {
    if (!navigationOpen) return;
    navigationGeneration += 1;
    navigationOpen = false;
    navigationLoading = false;
    navigationError = null;
    navigationBusy = false;
    const target = navigationReturnFocus;
    navigationReturnFocus = null;
    if (restoreFocus && target) {
      void tick().then(() => {
        if (target.isConnected) target.focus();
      });
    }
  }

  function toggleNavigation(trigger: HTMLElement | null) {
    if (navigationOpen) {
      closeNavigation();
      return;
    }
    openNavigation(trigger);
  }

  function expandEpubAncestors(rows: NavigationRow[], activeId: number) {
    const active = rows.find((row) => row.kind === "epub" && row.epubId === activeId);
    if (!active) return;
    const next = { ...expandedNavigationIds };
    let changed = false;
    for (const key of activeAncestors(rows, active.key)) {
      if (!next[key]) {
        next[key] = true;
        changed = true;
      }
    }
    if (changed) expandedNavigationIds = next;
  }

  function loadMarkdownHeadings() {
    const root = readerEl;
    const elements = root
      ? Array.from(
          root.querySelectorAll<HTMLElement>(
            ".prose h1, .prose h2, .prose h3, .prose h4, .prose h5, .prose h6",
          ),
        )
      : [];
    headingTargets = elements;
    const rows: NavigationRow[] = [];
    elements.forEach((element, index) => {
      const label = (element.textContent ?? "").replace(/\s+/g, " ").trim();
      if (!label) return;
      const level = Number(element.tagName.slice(1));
      rows.push({
        kind: "heading",
        key: `h${index}`,
        label,
        depth: Math.max(0, Math.min(5, (Number.isFinite(level) ? level : 1) - 1)),
        parentKey: null,
        hasChildren: false,
        index,
      });
    });
    navigationRows = rows;
  }

  async function loadPdfOutline(generation: number) {
    const doc = pdfDoc;
    const hash = reading?.hash;
    if (!doc || !hash) return;
    navigationRows = [];
    pdfOutlineDestinations = new Map();
    navigationLoading = true;
    const stale = () =>
      generation !== navigationGeneration ||
      doc !== pdfDoc ||
      reading?.hash !== hash ||
      !navigationOpen;
    try {
      const outline = await doc.getOutline();
      if (stale()) return;
      const { rows, destinations } = flattenPdfOutline(outline);
      pdfOutlineDestinations = destinations;
      navigationRows = rows;
    } catch {
      if (stale()) return;
      navigationRows = [];
      navigationError = "Could not load this PDF's outline.";
    } finally {
      if (!stale()) navigationLoading = false;
    }
  }

  function openNavigation(trigger: HTMLElement | null) {
    if (!reading) return;
    closeSearch(false);
    notesOpen = false;
    bookmarksOpen = false;
    settingsOpen = false;
    highlightMenu = null;
    readerMenu = null;
    navigationReturnFocus = trigger;
    navigationOpen = true;
    navigationError = null;
    navigationBusy = false;
    navigationGeneration += 1;
    const generation = navigationGeneration;
    if (reading.format === "epub") {
      navPageInput = "";
      navPercentInput = String(Math.round(readPercent * 100));
      const view = epubView;
      const rows = epubTocRows.length > 0 ? epubTocRows : flattenEpubToc(view?.book?.toc);
      navigationRows = rows;
      headingTargets = [];
      pdfOutlineDestinations = new Map();
      navigationLoading = false;
      const fallback = view?.lastLocation?.tocItem?.id;
      const activeId =
        activeEpubTocId ??
        (typeof fallback === "number" && Number.isFinite(fallback) ? fallback : null);
      if (activeId !== null) {
        activeEpubTocId = activeId;
        expandEpubAncestors(rows, activeId);
      }
    } else if (reading.format === "pdf") {
      navPageInput = String(pdfPage);
      navPercentInput = String(Math.round(readPercent * 100));
      headingTargets = [];
      void loadPdfOutline(generation);
    } else {
      const paged = readerOptions.mode === "paged";
      navPageInput = paged ? String(textPage) : "";
      navPercentInput = String(Math.round(readPercent * 100));
      pdfOutlineDestinations = new Map();
      navigationLoading = false;
      if (reading.format === "markdown") loadMarkdownHeadings();
      else {
        navigationRows = [];
        headingTargets = [];
      }
    }
    void tick().then(() => {
      if (navigationOpen) navigationCloseEl?.focus();
    });
  }

  function toggleNavigationExpanded(key: string) {
    expandedNavigationIds = { ...expandedNavigationIds, [key]: !expandedNavigationIds[key] };
  }

  function isNavigationTarget(row: NavigationRow): boolean {
    if (row.kind === "epub") return row.href !== null;
    if (row.kind === "pdf") return row.navigable;
    return true;
  }

  async function runNavigation(action: () => boolean | Promise<boolean>) {
    if (navigationBusy || !reading) return;
    const book = reading;
    navigationError = null;
    navigationBusy = true;
    try {
      const ok = await action();
      if (reading?.hash !== book.hash) return;
      if (!ok) {
        navigationError = "Could not go to that location.";
        return;
      }
      closeNavigation();
    } catch {
      if (reading?.hash === book.hash) navigationError = "Could not go to that location.";
    } finally {
      navigationBusy = false;
    }
  }

  /** Direct jumps (TOC, search, bookmarks, scrubber) bypass the chapter transition page. */
  function beginEpubDirectJump() {
    epubTransition = null;
    epubLastRendererStart = -1;
    epubSettleUntil = performance.now() + EPUB_SETTLE_MS;
  }

  async function jumpToEpubHref(href: string): Promise<boolean> {
    const view = epubView;
    const book = reading;
    if (!view || typeof view.goTo !== "function" || !book || book.format !== "epub") return false;
    beginEpubDirectJump();
    const resolved = await view.goTo(href);
    if (!resolved) return false;
    return epubView === view && reading?.hash === book.hash && reading?.format === "epub";
  }

  async function jumpToEpubFraction(ratio: number): Promise<boolean> {
    const view = epubView;
    const book = reading;
    if (!view || !book || book.format !== "epub") return false;
    beginEpubDirectJump();
    if (typeof view.goToFraction === "function") await view.goToFraction(ratio);
    else if (typeof view.goTo === "function") {
      const resolved = await view.goTo({ fraction: ratio });
      if (!resolved) return false;
    } else return false;
    return epubView === view && reading?.hash === book.hash && reading?.format === "epub";
  }

  async function jumpToPdfPage(page: number): Promise<boolean> {
    const doc = pdfDoc;
    const book = reading;
    if (!doc || !book || book.format !== "pdf" || pdfPages === 0) return false;
    const target = clampPage(page, pdfPages);
    if (readerOptions.mode === "scroll") {
      if (!readerEl || pdfScrollShells.length === 0) return false;
      scrollToPdfPage(target, prefersReducedMotion.current ? "auto" : "smooth");
      return pdfDoc === doc && reading?.hash === book.hash;
    }
    await goToPdfPage(target);
    return pdfDoc === doc && reading?.hash === book.hash && reading?.format === "pdf";
  }

  async function jumpToPdfDestination(key: string): Promise<boolean> {
    const doc = pdfDoc;
    const book = reading;
    if (!doc || !book || book.format !== "pdf" || !pdfOutlineDestinations.has(key)) return false;
    const page = await resolvePdfDestination(doc, pdfOutlineDestinations.get(key), pdfPages);
    if (reading?.hash !== book.hash || pdfDoc !== doc || reading?.format !== "pdf") return false;
    if (page === null) return false;
    return jumpToPdfPage(page);
  }

  function jumpToHeading(index: number): boolean {
    const book = reading;
    if (!book || book.format !== "markdown" || !readerEl) return false;
    const target = headingTargets[index];
    if (!target || !target.isConnected || !readerEl.contains(target)) return false;
    if (readerOptions.mode === "paged") {
      const host = pagedHost;
      const content = pagedContent;
      if (!host || !content || !content.contains(target)) return false;
      const page = textColumnPage(
        target.getBoundingClientRect().left - content.getBoundingClientRect().left,
        textPage,
        host.clientWidth,
        textPages,
      );
      textPageTo(page);
      return true;
    }
    target.scrollIntoView({
      block: "start",
      behavior: prefersReducedMotion.current ? "auto" : "smooth",
    });
    return true;
  }

  async function jumpToPercent(ratio: number): Promise<boolean> {
    const book = reading;
    if (!book) return false;
    const clamped = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
    if (book.format === "epub") return jumpToEpubFraction(clamped);
    if (book.format === "pdf") {
      if (!pdfDoc || pdfPages === 0) return false;
      return jumpToPdfPage(percentToPage(clamped, pdfPages));
    }
    if (book.format === "markdown" || book.format === "txt") {
      if (readerOptions.mode === "paged") {
        if (!pagedHost || !pagedContent) return false;
        textPageTo(percentToPage(clamped, textPages));
        return reading?.hash === book.hash;
      }
      if (!readerEl) return false;
      const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
      readerEl.scrollTo({
        top: max * clamped,
        behavior: prefersReducedMotion.current ? "auto" : "smooth",
      });
      return reading?.hash === book.hash;
    }
    return false;
  }

  function onNavigationRow(row: NavigationRow) {
    if (!isNavigationTarget(row)) {
      if (row.hasChildren) toggleNavigationExpanded(row.key);
      return;
    }
    if (row.kind === "epub" && row.href) {
      const href = row.href;
      void runNavigation(() => jumpToEpubHref(href));
    } else if (row.kind === "pdf") {
      void runNavigation(() => jumpToPdfDestination(row.key));
    } else if (row.kind === "heading") {
      const index = row.index;
      void runNavigation(() => jumpToHeading(index));
    }
  }

  // ---------- In-book search ----------

  const SEARCH_DEBOUNCE_MS = 350;

  function clearSearchState() {
    searchPhase = "idle";
    searchResults = [];
    searchSelectedIndex = -1;
    searchProgress = null;
    searchTruncated = false;
    searchCancelled = false;
    searchError = null;
  }

  /** Invalidate the active run; EPUB generators only stop at yields. */
  function cancelActiveSearch(clearEpub: boolean) {
    clearTimeout(searchDebounce);
    searchDebounce = undefined;
    searchGeneration += 1;
    const iterator = activeSearchIterator;
    activeSearchIterator = null;
    if (iterator) {
      try {
        void Promise.resolve(iterator.return?.(undefined)).catch(() => {});
      } catch {
        // Generator already completed.
      }
    }
    if (clearEpub) {
      try {
        epubView?.clearSearch?.();
      } catch {
        // The view may already be torn down.
      }
    }
  }

  function resetSearch() {
    cancelActiveSearch(true);
    searchOpen = false;
    searchQuery = "";
    searchCommittedQuery = "";
    searchReturnFocus = null;
    clearSearchState();
  }

  function closeSearch(restoreFocus = true) {
    if (!searchOpen) return;
    const target = searchReturnFocus;
    resetSearch();
    if (restoreFocus && target?.isConnected) {
      void tick().then(() => {
        if (!searchOpen && target.isConnected) target.focus();
      });
    }
  }

  function openSearch(trigger: HTMLElement | null = null, focusInput = true) {
    if (!reading || editing || readerLoading) return;
    if (searchOpen) {
      if (focusInput) void tick().then(() => searchInputEl?.focus());
      return;
    }
    closeNavigation(false);
    bookmarksOpen = false;
    notesOpen = false;
    settingsOpen = false;
    highlightMenu = null;
    readerMenu = null;
    searchReturnFocus =
      trigger ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    searchOpen = true;
    searchError = null;
    void tick().then(() => {
      if (!searchOpen) return;
      if (focusInput) searchInputEl?.focus();
      else searchCloseEl?.focus();
    });
  }

  function toggleSearch(trigger: HTMLElement | null) {
    if (searchOpen) {
      closeSearch();
      return;
    }
    openSearch(trigger, !isTouchLayout());
  }

  async function runPdfSearch(doc: PDFDocumentProxy, hash: string, query: string, generation: number) {
    const stale = () =>
      generation !== searchGeneration || !searchOpen || reading?.hash !== hash || pdfDoc !== doc;
    const total = doc.numPages;
    let collected = 0;
    let truncated = false;
    try {
      for (let pageNumber = 1; pageNumber <= total; pageNumber += 1) {
        if (stale()) return;
        if (collected >= SEARCH_RESULT_CAP) {
          truncated = true;
          break;
        }
        const page = await doc.getPage(pageNumber);
        if (stale()) return;
        const content = await page.getTextContent();
        if (stale()) return;
        const found = pdfPageResults(pageNumber, pdfItemsToText(content.items), query, {
          cap: SEARCH_RESULT_CAP - collected,
        });
        if (found.results.length > 0) {
          collected += found.results.length;
          searchResults = [...searchResults, ...found.results];
        }
        searchProgress = { done: pageNumber, total };
        if (found.truncated) {
          truncated = true;
          break;
        }
      }
      if (stale()) return;
      searchTruncated = truncated;
      searchProgress = null;
      searchPhase = "done";
    } catch {
      if (stale()) return;
      searchProgress = null;
      searchError = "Could not search this PDF.";
      searchPhase = "error";
    }
  }

  async function runEpubSearch(
    view: FoliateView,
    hash: string,
    query: string,
    generation: number,
  ) {
    // One view.search at a time per view: an in-flight section finishes first.
    const previous = epubSearchSettled;
    let settle!: () => void;
    epubSearchSettled = new Promise<void>((resolve) => {
      settle = resolve;
    });
    let keepOverlays = false;
    const stale = () =>
      generation !== searchGeneration || !searchOpen || reading?.hash !== hash || epubView !== view;
    try {
      await previous;
      if (stale() || !view.search) return;
      const sections = Array.isArray(view.book?.sections) ? view.book.sections.length : 0;
      const iterator = view.search({ query });
      activeSearchIterator = iterator;
      try {
        for (;;) {
          const step = await iterator.next();
          if (stale()) break;
          if (step.done) {
            keepOverlays = true;
            break;
          }
          const event = step.value;
          if (event === "done") {
            keepOverlays = true;
            break;
          }
          if (!event || typeof event !== "object") continue;
          if (event.subitems !== undefined) {
            const { results, truncated } = epubResultsFromSubitems(
              event.label,
              event.subitems,
              searchResults.length,
              SEARCH_RESULT_CAP,
            );
            if (results.length > 0) searchResults = [...searchResults, ...results];
            if (truncated) {
              searchTruncated = true;
              keepOverlays = true;
              break;
            }
          } else if (event.progress !== undefined) {
            const progress = epubScanProgress(event.progress, sections);
            if (progress) searchProgress = progress;
          }
        }
        try {
          await iterator.return?.(undefined);
        } catch {
          // Generator already closed.
        }
      } finally {
        if (activeSearchIterator === iterator) activeSearchIterator = null;
      }
      if (stale()) return;
      searchProgress = null;
      searchPhase = "done";
    } catch {
      if (stale()) return;
      searchProgress = null;
      searchError = "Could not search this book.";
      searchPhase = "error";
    } finally {
      if (!keepOverlays) {
        try {
          view.clearSearch?.();
        } catch {
          // View already torn down.
        }
      }
      settle();
    }
  }

  async function runSearch(query: string) {
    if (!reading || !searchOpen || normalizeSearchQuery(searchQuery) !== query) return;
    const book = reading;
    const hash = book.hash;
    const generation = ++searchGeneration;
    searchCommittedQuery = query;
    searchPhase = "running";
    searchProgress = null;
    searchTruncated = false;
    searchCancelled = false;
    searchError = null;
    searchResults = [];
    searchSelectedIndex = -1;
    if (book.format === "epub") {
      const view = epubView;
      if (!view?.search) {
        searchPhase = "error";
        searchError = "Search is not available for this book.";
        return;
      }
      await runEpubSearch(view, hash, query, generation);
    } else if (book.format === "pdf") {
      const doc = pdfDoc;
      if (!doc) {
        searchPhase = "error";
        searchError = "This PDF is still loading. Try again in a moment.";
        return;
      }
      searchProgress = { done: 0, total: Math.max(1, doc.numPages) };
      await runPdfSearch(doc, hash, query, generation);
    } else {
      const container = readerEl?.querySelector<HTMLElement>(".prose");
      if (!container) {
        searchPhase = "error";
        searchError = "This book's text is not ready yet.";
        return;
      }
      const { results, truncated } = buildTextSearchResults(container.textContent ?? "", query);
      if (generation !== searchGeneration || !searchOpen || reading?.hash !== hash) return;
      searchResults = results;
      searchTruncated = truncated;
      searchPhase = "done";
    }
  }

  function queueSearch() {
    cancelActiveSearch(true);
    searchCommittedQuery = "";
    clearSearchState();
    const query = normalizeSearchQuery(searchQuery);
    if (!reading || !searchOpen || !isSearchableQuery(query)) return;
    searchPhase = "running";
    searchDebounce = setTimeout(() => {
      searchDebounce = undefined;
      void runSearch(query);
    }, SEARCH_DEBOUNCE_MS);
  }

  function onSearchInput(event: Event) {
    searchQuery = (event.currentTarget as HTMLInputElement).value;
    queueSearch();
  }

  function clearSearchInput() {
    searchQuery = "";
    queueSearch();
    if (!isTouchLayout()) searchInputEl?.focus();
  }

  function cancelSearch() {
    if (searchPhase !== "running") return;
    cancelActiveSearch(true);
    searchProgress = null;
    searchPhase = "done";
    searchCancelled = true;
    searchError = null;
  }

  function submitSearch() {
    if (!reading || !searchOpen) return;
    const query = normalizeSearchQuery(searchQuery);
    if (!isSearchableQuery(query)) return;
    if (
      query !== searchCommittedQuery ||
      searchPhase === "idle" ||
      searchPhase === "error" ||
      (searchCancelled && searchResults.length === 0)
    ) {
      clearTimeout(searchDebounce);
      searchDebounce = undefined;
      cancelActiveSearch(true);
      clearSearchState();
      void runSearch(query);
      return;
    }
    if (searchResults.length > 0) {
      const index =
        searchSelectedIndex >= 0 && searchSelectedIndex < searchResults.length
          ? searchSelectedIndex
          : 0;
      void jumpToSearchResult(searchResults[index]);
    }
  }

  function onSearchInputKeydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      moveSearchSelection(1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      moveSearchSelection(-1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      submitSearch();
    } else if (event.key === "Escape") {
      event.preventDefault();
    }
  }

  function moveSearchSelection(delta: number) {
    const count = searchResults.length;
    if (count === 0) return;
    const current = searchSelectedIndex;
    const next =
      current < 0 || current >= count
        ? delta > 0
          ? 0
          : count - 1
        : (current + delta + count) % count;
    searchSelectedIndex = next;
    void tick().then(() => {
      searchListEl
        ?.querySelector<HTMLElement>(`[data-search-index="${next}"]`)
        ?.scrollIntoView({ block: "nearest" });
    });
  }

  async function jumpToSearchResult(result: BookSearchResult) {
    if (!reading) return;
    const hash = reading.hash;
    closeSearch(false);
    try {
      if (result.target.kind === "epub") {
        const view = epubView;
        if (reading?.hash !== hash || !view?.goTo) return;
        beginEpubDirectJump();
        await view.goTo(result.target.cfi);
      } else if (result.target.kind === "pdf") {
        if (reading?.hash !== hash) return;
        if (readerOptions.mode === "scroll") {
          scrollToPdfPage(result.target.page, prefersReducedMotion.current ? "auto" : "smooth");
        } else {
          await goToPdfPage(result.target.page);
        }
      } else {
        if (reading?.hash !== hash) return;
        jumpToTextOffsets(result.target.start, result.target.end);
      }
      pokeChrome();
    } catch {
      // A failed jump leaves the reader where it was.
    }
  }

  function jumpToTextOffsets(start: number, end: number): boolean {
    const book = reading;
    if (!book || (book.format !== "markdown" && book.format !== "txt")) return false;
    const container = readerEl?.querySelector<HTMLElement>(".prose");
    if (!container) return false;
    const range = rangeFromOffsets(container, start, end);
    if (!range) return false;
    let rect: DOMRect | null = null;
    for (const candidate of Array.from(range.getClientRects())) {
      if (candidate.width > 0 || candidate.height > 0) {
        rect = candidate;
        break;
      }
    }
    if (!rect) {
      const box = range.getBoundingClientRect();
      if (box.width > 0 || box.height > 0) rect = box;
    }
    if (!rect) return false;
    if (readerOptions.mode === "paged") {
      const host = pagedHost;
      const content = pagedContent;
      if (!host || !content || !content.contains(range.startContainer)) return false;
      const page = textColumnPage(
        rect.left - content.getBoundingClientRect().left,
        textPage,
        host.clientWidth,
        textPages,
      );
      textPageTo(page);
    } else if (readerEl) {
      const top =
        readerEl.scrollTop +
        (rect.top - readerEl.getBoundingClientRect().top) -
        Math.max(24, readerEl.clientHeight * 0.3);
      readerEl.scrollTo({
        top: Math.max(0, top),
        behavior: prefersReducedMotion.current ? "auto" : "smooth",
      });
    }
    return true;
  }

  function submitPageJump() {
    const raw = navPageInput.trim();
    if (!raw || !reading) return;
    const page = Number(raw);
    if (!Number.isFinite(page)) {
      navigationError = "Enter a page number.";
      return;
    }
    if (reading.format === "pdf") {
      void runNavigation(() => jumpToPdfPage(page));
    } else if (reading.format === "markdown" || reading.format === "txt") {
      void runNavigation(() => {
        if (readerOptions.mode !== "paged" || !pagedHost || !pagedContent) return false;
        const book = reading;
        if (!book) return false;
        textPageTo(clampPage(page, textPages));
        return reading?.hash === book.hash;
      });
    }
  }

  function submitPercentJump() {
    const raw = navPercentInput.trim();
    if (!raw) return;
    const percent = Number(raw);
    if (!Number.isFinite(percent)) {
      navigationError = "Enter a percent between 0 and 100.";
      return;
    }
    void runNavigation(() => jumpToPercent(percent / 100));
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

  /** Text selection snapshot for Markdown/TXT prose; null when nothing is selected. */
  function textSelectionSnapshot(kind: "text" = "text"): PendingSelection | null {
    if (!reading || editing) return null;
    if (reading.format !== "markdown" && reading.format !== "txt") return null;
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return null;
    const range = selection.getRangeAt(0);
    const container = textContainerForRange(range);
    if (!container) return null;
    const rawQuote = selection.toString();
    const offsets = rangeOffsetsIn(container, range);
    if (!rawQuote.trim() || !offsets) return null;
    const fullText = container.textContent ?? "";
    const total = fullText.length || 1;
    const percent = Math.min(1, Math.max(0, offsets.start / total));
    const box = range.getBoundingClientRect();
    const x = Math.min(window.innerWidth - 84, Math.max(84, box.left + box.width / 2));
    let y = box.top - 28;
    if (y < 30) y = box.bottom + 28;
    y = Math.min(window.innerHeight - 26, Math.max(26, y));
    return {
      kind,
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
  }

  function scheduleSelectionProbe() {
    cancelAnimationFrame(selectionFrame);
    selectionFrame = requestAnimationFrame(() => {
      if (!reading || editing) {
        pendingSelection = null;
        return;
      }
      if (reading.format === "pdf") {
        pendingSelection = pdfSelectionSnapshot();
        return;
      }
      if (reading.format === "epub") return;
      pendingSelection = textSelectionSnapshot();
    });
  }

  function round4(value: number): number {
    return Math.round(value * 10_000) / 10_000;
  }

  /** PDF text-layer selection snapshot; null when nothing usable is selected. */
  function pdfSelectionSnapshot(): PendingSelection | null {
    if (!reading || editing) return null;
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return null;
    const range = selection.getRangeAt(0);
    const textLayer = selectionOwner(range.startContainer)?.closest<HTMLElement>(".textLayer");
    if (!textLayer || !textLayer.contains(range.endContainer)) return null;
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
      return null;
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
    if (rects.length === 0) return null;
    const rangeBox = range.getBoundingClientRect();
    const x = Math.min(window.innerWidth - 84, Math.max(84, rangeBox.left + rangeBox.width / 2));
    let y = rangeBox.top - 28;
    if (y < 30) y = rangeBox.bottom + 28;
    y = Math.min(window.innerHeight - 26, Math.max(26, y));
    return {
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
    // Menu and toolbar presses act on the pending selection; keep it alive for the click.
    if (target?.closest?.(".selection-toolbar, .reader-menu, .highlight-menu, .book-menu")) return;
    pendingSelection = null;
  }

  /** EPUB iframe selection snapshot (parent-viewport coordinates); null when empty. */
  function epubSelectionSnapshot(
    view: FoliateView,
    doc: Document,
    index: number,
  ): PendingSelection | null {
    if (!reading || reading.format !== "epub" || editing) return null;
    const selection = doc.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return null;
    const range = selection.getRangeAt(0);
    const rawQuote = selection.toString();
    if (!rawQuote.trim()) return null;
    let cfi = "";
    try {
      cfi = view.getCFI?.(index, range) ?? "";
    } catch {
      cfi = "";
    }
    if (!cfi) return null;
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
    return {
      kind: "epub",
      quote: clipAnnotationQuote(rawQuote),
      locator: JSON.stringify({ kind: "epub", cfi, fraction: readPercent }),
      x,
      y,
    };
  }

  function probeEpubSelection(view: FoliateView, doc: Document, index: number, hash: string) {
    if (reading?.hash !== hash || reading.format !== "epub" || editing) return;
    const next = epubSelectionSnapshot(view, doc, index);
    if (next) pendingSelection = next;
    else if (pendingSelection?.kind === "epub") pendingSelection = null;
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
      if (highlightMenu?.annotation.id === annotation.id) closeHighlightMenu(false);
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
      beginEpubDirectJump();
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
      if (offset > nodeStart && nodeStart < end) {
        const from = Math.max(0, start - nodeStart);
        const to = Math.min(length, end - nodeStart);
        if (to > from) segments.push({ node: text, from, to });
      }
      current = walker.nextNode();
    }
    for (const segment of segments) {
      let target = segment.node;
      if (segment.from > 0) target = target.splitText(segment.from);
      if (segment.to < target.data.length) target.splitText(segment.to);
      const mark = document.createElement("mark");
      mark.className = "annotation-mark-text";
      mark.dataset.annotationId = String(id);
      target.parentNode?.insertBefore(mark, target);
      mark.append(target);
    }
  }

  /** DOM Range for text offsets measured against `root.textContent`. */
  function rangeFromOffsets(root: HTMLElement, start: number, end: number): Range | null {
    if (!Number.isFinite(start) || !Number.isFinite(end) || start < 0 || end <= start) return null;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    let offset = 0;
    let startSet = false;
    let node = walker.nextNode();
    while (node) {
      const text = node as Text;
      const length = text.data.length;
      const nodeEnd = offset + length;
      if (!startSet && start < nodeEnd) {
        range.setStart(text, Math.max(0, start - offset));
        startSet = true;
      }
      if (startSet && end <= nodeEnd) {
        range.setEnd(text, Math.max(0, end - offset));
        return range;
      }
      offset = nodeEnd;
      node = walker.nextNode();
    }
    if (startSet) {
      range.setEnd(root, root.childNodes.length);
      return range;
    }
    return null;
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
    progressUpdatedAt[hash] = Date.now() / 1000;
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

  // Save now instead of waiting out the debounce: backgrounding/destroying the
  // WebView can kill the timer before it fires.
  function flushPendingSave() {
    clearTimeout(saveTimer);
    saveTimer = undefined;
    if (reading) void persistProgress(reading.hash, readPercent, currentLocator());
  }

  function onVisibilityChange() {
    if (document.hidden) {
      flushPendingSave();
      return;
    }
    if (syncInfo?.configured && !syncInFlight && !syncOpen) void runSync(false);
  }

  function currentLocator(): string {
    if (!reading) return "{}";
    if (reading.format === "pdf") return makePdfLocator(pdfPage, pdfPages || 1);
    if (reading.format === "epub") return makeCfiLocator(lastCfi, readPercent);
    if (readerOptions.mode === "paged") return makePdfLocator(textPage, textPages || 1);
    return makeScrollLocator(readPercent);
  }

  function teardownEpub() {
    resetNavigation();
    resetSearch();
    for (const cleanup of epubGestureCleanups) cleanup();
    epubGestureCleanups = [];
    epubLastRendererStart = -1;
    epubSettleUntil = 0;
    epubTransitionWheelUnlockAt = 0;
    epubTransition = null;
    transitionPress = null;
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
    viewportWidth = window.innerWidth;
    if (!reading) return;
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      if (!reading) return;
      if (reading.format === "pdf") {
        if (readerOptions.mode === "scroll") void setupPdfScroll(pdfPage);
        else void renderPdfPage();
      } else if (reading.format === "epub") {
        const columns = effectiveEpubColumns(readerOptions.columns, window.innerWidth);
        if (columns !== appliedEpubColumns) {
          appliedEpubColumns = columns;
          scheduleEpubReload();
        }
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
    epubTocRows = flattenEpubToc(view.book?.toc);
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
      const detail = (event as CustomEvent).detail as {
        cfi?: string;
        fraction?: number;
        tocItem?: { id?: unknown } | null;
      };
      const fraction =
        typeof detail.fraction === "number" && Number.isFinite(detail.fraction)
          ? Math.min(1, Math.max(0, detail.fraction))
          : readPercent;
      readPercent = fraction;
      if (typeof detail.cfi === "string" && detail.cfi.length > 0) lastCfi = detail.cfi;
      const tocId = detail.tocItem?.id;
      if (typeof tocId === "number" && Number.isFinite(tocId)) {
        activeEpubTocId = tocId;
        if (navigationOpen) expandEpubAncestors(navigationRows, tocId);
      }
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
        (rects) => overlayerModule.Overlayer.highlight(rects, { color: "#f2c14e" }),
        {},
      );
    });
    view.addEventListener("load", (event) => {
      if (reading?.hash !== hash) return;
      const detail = (event as CustomEvent).detail as { doc?: Document; index?: number };
      if (detail?.doc && typeof detail.index === "number") {
        // A section just loaded: establish a fresh scroll baseline and let layout settle
        // so the transition page does not pop back in at the new position.
        epubLastRendererStart = -1;
        epubSettleUntil = performance.now() + EPUB_SETTLE_MS;
        if (epubTransition && epubTransition.to !== detail.index) epubTransition = null;
        attachEpubSelection(view, detail.doc, detail.index, hash);
        attachEpubGestures(view, detail.doc, detail.index, hash);
      }
      scheduleEpubAnnotationSync();
    });
    // Scrolled mode scrolls the paginator's own container, so watch it there.
    const renderer = view.renderer;
    if (renderer?.addEventListener) {
      const onSectionScroll = () => {
        if (reading?.hash !== hash || readerOptions.mode !== "scroll") return;
        const stats = epubScrollStats(renderer);
        if (!stats) return;
        const previousStart = epubLastRendererStart;
        epubLastRendererStart = stats.start;
        if (isTouchLayout()) {
          if (stats.start > epubLastScroll + 8) {
            chromeHidden = true;
            clearTimeout(chromeTimer);
          } else if (stats.start < epubLastScroll - 8) {
            pokeChrome();
          }
          epubLastScroll = stats.start;
        }
        if (previousStart < 0 || epubTransition || epubNavigationBlocked()) return;
        if (performance.now() < epubSettleUntil) return;
        const delta = stats.start - previousStart;
        // Larger-than-viewport jumps are seeks (scrubber, TOC), not reading scrolls.
        if (Math.abs(delta) < 0.5 || Math.abs(delta) > stats.size) return;
        const dir: 1 | -1 = delta > 0 ? 1 : -1;
        if (dir > 0 ? stats.viewSize - stats.end > EPUB_EDGE_PX : stats.start > EPUB_TOP_PX) return;
        const index = epubSectionIndex();
        if (index === null) return;
        const to = adjacentLinearSection(view.book?.sections ?? [], index, dir);
        if (to !== null) showEpubTransition(dir, index, to);
      };
      renderer.addEventListener("scroll", onSectionScroll);
      epubGestureCleanups.push(() => renderer.removeEventListener?.("scroll", onSectionScroll));
    }
    view.renderer?.setAttribute?.(
      "flow",
      readerOptions.mode === "scroll" ? "scrolled" : "paginated",
    );
    view.renderer?.setAttribute?.("no-touch-swipe", "");
    // Scrolled mode's #scrollTo only animates when the renderer opts in.
    if (readerOptions.mode === "scroll" && !prefersReducedMotion.current) {
      view.renderer?.setAttribute?.("animated", "");
    }
    appliedEpubColumns = effectiveEpubColumns(readerOptions.columns, window.innerWidth);
    view.renderer?.setAttribute?.("max-column-count", String(appliedEpubColumns));
    view.renderer?.setStyles(
      buildEpubStyles(
        readerOptions.fontSize,
        readerOptions.direction === "vertical",
        resolveTheme(themeMode, systemDark),
      ),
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

  const EPUB_EDGE_PX = 48;
  const EPUB_TOP_PX = 4;
  const EPUB_SETTLE_MS = 320;
  const EPUB_TRANSITION_WHEEL_MS = 220;
  const WHEEL_TURN_COOLDOWN_MS = 300;

  type EpubBoundary =
    | { kind: "none" }
    | { kind: "book" }
    | { kind: "section"; from: number; to: number };

  function epubScrollStats(renderer: FoliateView["renderer"] | undefined): {
    start: number;
    end: number;
    viewSize: number;
    size: number;
  } | null {
    if (!renderer) return null;
    const { start, end, viewSize, size } = renderer;
    if (
      typeof start !== "number" ||
      !Number.isFinite(start) ||
      typeof end !== "number" ||
      !Number.isFinite(end) ||
      typeof viewSize !== "number" ||
      !Number.isFinite(viewSize) ||
      typeof size !== "number" ||
      !Number.isFinite(size) ||
      size <= 0
    ) {
      return null;
    }
    return { start, end, viewSize, size };
  }

  function epubHasActiveSelection(): boolean {
    for (const content of epubView?.renderer?.getContents?.() ?? []) {
      const sel = content.doc?.getSelection();
      if (sel && !sel.isCollapsed && sel.toString().trim().length > 0) return true;
    }
    return false;
  }

  function epubNavigationBlocked(): boolean {
    if (!reading || reading.format !== "epub" || editing) return true;
    if (settingsOpen || notesOpen || bookmarksOpen || navigationOpen || searchOpen) return true;
    if (pendingSelection || highlightMenu || readerMenu || scrubbing) return true;
    return epubHasActiveSelection();
  }

  function epubSectionIndex(): number | null {
    const index = epubView?.renderer?.getContents?.()[0]?.index;
    return typeof index === "number" && Number.isFinite(index) ? index : null;
  }

  /** Whether a step in `dir` sits on a section (or book) boundary right now. */
  function epubBoundary(dir: 1 | -1): EpubBoundary {
    const view = epubView;
    const renderer = view?.renderer;
    const index = epubSectionIndex();
    if (!view || !renderer || index === null) return { kind: "none" };
    let atEdge: boolean;
    if (readerOptions.mode === "paged") {
      const { page, pages } = renderer;
      if (
        typeof page !== "number" ||
        typeof pages !== "number" ||
        !Number.isFinite(page) ||
        !Number.isFinite(pages)
      ) {
        return { kind: "none" };
      }
      atEdge = dir > 0 ? page >= pages - 2 : page <= 1;
    } else {
      const stats = epubScrollStats(renderer);
      if (!stats) return { kind: "none" };
      atEdge = dir > 0 ? stats.viewSize - stats.end <= EPUB_EDGE_PX : stats.start <= EPUB_TOP_PX;
    }
    if (!atEdge) return { kind: "none" };
    const to = adjacentLinearSection(view.book?.sections ?? [], index, dir);
    return to === null ? { kind: "book" } : { kind: "section", from: index, to };
  }

  function epubSourceLine(): string {
    if (!reading) return "";
    return titleFromPath(reading.path).trim() || formatName(reading.format);
  }

  function epubSectionSide(index: number, hint: EpubTocRow | null): EpubTransitionSide {
    return {
      label: epubSectionLabel(epubTocRows, epubView?.book?.sections ?? [], index, hint),
      source: epubSourceLine(),
    };
  }

  function showEpubTransition(dir: 1 | -1, from: number, to: number) {
    const view = epubView;
    if (!reading || reading.format !== "epub" || !view || epubTransition) return;
    for (const content of view.renderer?.getContents?.() ?? []) {
      content.doc?.getSelection()?.removeAllRanges();
    }
    const neighbors = tocNeighbors(epubTocRows, activeEpubTocId);
    const fromSide = epubSectionSide(from, neighbors.current);
    const toSide = epubSectionSide(to, dir > 0 ? neighbors.next : neighbors.prev);
    epubTransition =
      dir > 0
        ? { direction: "forward", from, to, previous: fromSide, current: toSide }
        : { direction: "back", from, to, previous: toSide, current: fromSide };
    epubTransitionWheelUnlockAt = performance.now() + EPUB_TRANSITION_WHEEL_MS;
    transitionPress = null;
    highlightMenu = null;
    readerMenu = null;
    pokeChrome();
    void tick().then(() => {
      if (epubTransition) epubTransitionEl?.focus({ preventScroll: true });
    });
  }

  async function epubGoToSection(index: number, toEnd: boolean): Promise<boolean> {
    const view = epubView;
    const renderer = view?.renderer;
    if (!view || !renderer || typeof renderer.goTo !== "function") return false;
    const anchor = toEnd ? () => 1 : () => 0;
    // The paginator ignores goTo while a page-turn animation holds its lock; retry briefly.
    for (let attempt = 0; attempt < 4; attempt++) {
      try {
        await renderer.goTo({ index, anchor });
      } catch {
        return false;
      }
      if (epubView !== view) return false;
      if (epubSectionIndex() === index) return true;
      await new Promise((resolve) => setTimeout(resolve, 110));
    }
    return false;
  }

  function completeEpubTransition(transition: EpubTransitionState) {
    epubSettleUntil = performance.now() + EPUB_SETTLE_MS;
    epubLastRendererStart = -1;
    epubLastScroll = 0;
    void epubGoToSection(transition.to, transition.direction === "back").then(() => {
      epubSettleUntil = performance.now() + EPUB_SETTLE_MS;
    });
  }

  function cancelEpubTransition() {
    epubTransition = null;
    transitionPress = null;
  }

  /** Continue in the transition's direction; the opposite action dismisses it. */
  function epubTransitionAct(dir: 1 | -1) {
    const transition = epubTransition;
    if (!transition) return;
    const forward = transition.direction === "forward";
    if ((forward ? 1 : -1) !== dir) {
      cancelEpubTransition();
      return;
    }
    cancelEpubTransition();
    completeEpubTransition(transition);
  }

  function scrollReaderBy(direction: 1 | -1) {
    if (!readerEl) return;
    readerEl.scrollBy({
      top: Math.round(readerEl.clientHeight * 0.8) * direction,
      behavior: prefersReducedMotion.current ? "auto" : "smooth",
    });
  }

  function epubStep(forward: boolean) {
    const view = epubView;
    if (!view) return;
    const dir: 1 | -1 = forward ? 1 : -1;
    if (readerOptions.mode === "scroll") {
      epubScrollStep(dir);
      return;
    }
    if (epubTransition) {
      epubTransitionAct(dir);
      return;
    }
    const boundary = epubBoundary(dir);
    if (boundary.kind === "book") return;
    if (boundary.kind === "section") {
      showEpubTransition(dir, boundary.from, boundary.to);
      return;
    }
    const turned = forward ? view.next() : view.prev();
    void Promise.resolve(turned).catch(() => {});
  }

  function epubScrollStep(dir: 1 | -1) {
    const view = epubView;
    if (!view || !epubScrollStats(view.renderer)) return;
    if (epubTransition) {
      epubTransitionAct(dir);
      return;
    }
    const boundary = epubBoundary(dir);
    if (boundary.kind === "book") return;
    if (boundary.kind === "section") {
      showEpubTransition(dir, boundary.from, boundary.to);
      return;
    }
    const distance = Math.max(120, Math.round((view.clientHeight || window.innerHeight) * 0.8));
    const turned = dir > 0 ? view.next(distance) : view.prev(distance);
    void Promise.resolve(turned).catch(() => {});
  }

  function wheelTurnBlocked(target: EventTarget | null): boolean {
    if (!reading || editing) return true;
    if (settingsOpen || notesOpen || bookmarksOpen || navigationOpen || searchOpen) return true;
    if (pendingSelection || highlightMenu || readerMenu) return true;
    if (isInteractiveTarget(target)) return true;
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && selection.toString().trim().length > 0) return true;
    return reading.format === "epub" && epubHasActiveSelection();
  }

  function turnPageByWheel(event: WheelEvent): boolean {
    if (event.ctrlKey || event.metaKey) return false;
    if (readerOptions.mode !== "paged" || event.deltaY === 0) return false;
    if (wheelTurnBlocked(event.target)) return false;
    event.preventDefault();
    const now = performance.now();
    if (now < wheelTurnLockedUntil) return true;
    wheelTurnLockedUntil = now + WHEEL_TURN_COOLDOWN_MS;
    stepReader(event.deltaY > 0 ? 1 : -1);
    return true;
  }

  function onStageWheel(event: WheelEvent) {
    if (epubTransition) {
      if (event.ctrlKey || event.metaKey || event.deltaY === 0) return;
      event.preventDefault();
      // Absorb wheel momentum from the scroll that revealed the page; a later,
      // separate wheel gesture continues past it.
      if (performance.now() < epubTransitionWheelUnlockAt) {
        epubTransitionWheelUnlockAt = performance.now() + EPUB_TRANSITION_WHEEL_MS;
        return;
      }
      epubTransitionAct(event.deltaY > 0 ? 1 : -1);
      return;
    }
    if (turnPageByWheel(event)) return;
  }

  function epubWheel(view: FoliateView, event: WheelEvent) {
    if (event.ctrlKey || event.metaKey) return;
    if (readerOptions.mode === "paged") {
      turnPageByWheel(event);
      return;
    }
    if (event.deltaY === 0) return;
    if (epubTransition || epubNavigationBlocked()) return;
    if (performance.now() < epubSettleUntil) return;
    const stats = epubScrollStats(view.renderer);
    const index = epubSectionIndex();
    if (!stats || index === null) return;
    const dir: 1 | -1 = event.deltaY > 0 ? 1 : -1;
    const atEdge =
      dir > 0 ? stats.viewSize - stats.end <= EPUB_EDGE_PX : stats.start <= EPUB_TOP_PX;
    if (!atEdge) return;
    const to = adjacentLinearSection(view.book?.sections ?? [], index, dir);
    if (to === null) return;
    event.preventDefault();
    showEpubTransition(dir, index, to);
  }

  function stepReader(delta: number) {
    if (!reading) return;
    highlightMenu = null;
    if (reading.format === "pdf") pdfStep(delta);
    else if (reading.format === "epub") void epubStep(delta > 0);
    else textStep(delta);
    pokeChrome();
  }

  // ---------- Immersive touch chrome ----------

  function pokeChrome() {
    if (!reading || !isTouchLayout()) return;
    chromeHidden = false;
    clearTimeout(chromeTimer);
    if (readerOptions.mode === "paged" && !editing) {
      chromeTimer = setTimeout(() => {
        if (
          reading &&
          !settingsOpen &&
          !notesOpen &&
          !bookmarksOpen &&
          !navigationOpen &&
          !searchOpen &&
          !editing
        ) {
          chromeHidden = true;
        }
      }, 3000);
    }
  }

  function toggleChrome() {
    if (chromeHidden) pokeChrome();
    else {
      clearTimeout(chromeTimer);
      chromeHidden = true;
    }
  }

  function gestureBlocked(target: EventTarget | null, selection: Selection | null): boolean {
    if (!reading || editing || settingsOpen || notesOpen || bookmarksOpen || navigationOpen || searchOpen || pendingSelection) {
      return true;
    }
    if (isInteractiveTarget(target)) return true;
    if (selection && !selection.isCollapsed) return true;
    return false;
  }

  function hasHorizontalScroll(target: EventTarget | null, boundary: HTMLElement | null): boolean {
    let node = target as HTMLElement | null;
    while (node && node !== boundary) {
      if (node.scrollWidth > node.clientWidth + 1) {
        const overflowX = getComputedStyle(node).overflowX;
        if (overflowX === "auto" || overflowX === "scroll") return true;
      }
      node = node.parentElement;
    }
    return false;
  }

  function pdfAnnotationAt(x: number, y: number): Annotation | null {
    if (!readerEl || reading?.format !== "pdf") return null;
    const byId = new Map(annotations.map((annotation) => [String(annotation.id), annotation]));
    let best: { annotation: Annotation; area: number } | null = null;
    for (const mark of readerEl.querySelectorAll<HTMLElement>(".pdf-annotation-mark")) {
      const rect = mark.getBoundingClientRect();
      if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) continue;
      const annotation = byId.get(mark.dataset.annotationId ?? "");
      if (!annotation) continue;
      const area = rect.width * rect.height;
      if (!best || area < best.area) best = { annotation, area };
    }
    return best?.annotation ?? null;
  }

  function markAnnotation(target: EventTarget | null): Annotation | null {
    const mark = target instanceof Element ? target.closest<HTMLElement>("mark.annotation-mark-text") : null;
    const id = mark?.dataset.annotationId;
    if (!id) return null;
    return annotations.find((annotation) => String(annotation.id) === id) ?? null;
  }

  function resolveStageHighlight(event: PointerEvent): { annotation: Annotation; x: number; y: number } | null {
    if (!reading || editing) return null;
    let annotation: Annotation | null = null;
    if (reading.format === "pdf") annotation = pdfAnnotationAt(event.clientX, event.clientY);
    else if (reading.format === "markdown" || reading.format === "txt") annotation = markAnnotation(event.target);
    return annotation ? { annotation, x: event.clientX, y: event.clientY } : null;
  }

  function beginHighlightTap(
    event: PointerEvent,
    selection: () => Selection | null,
    resolve: (event: PointerEvent) => { annotation: Annotation; x: number; y: number } | null,
  ) {
    highlightTap = null;
    if (!reading || editing || settingsOpen || bookmarksOpen || navigationOpen || searchOpen || pendingSelection) return;
    if (!event.isPrimary || isInteractiveTarget(event.target)) return;
    const active = selection();
    if (active && !active.isCollapsed) return;
    highlightTap = {
      x: event.clientX,
      y: event.clientY,
      t: Date.now(),
      pointerId: event.pointerId,
      pointerType: event.pointerType || "mouse",
      selection,
      resolve,
    };
  }

  function endHighlightTap(event: PointerEvent): boolean {
    const tap = highlightTap;
    highlightTap = null;
    if (!tap || event.pointerId !== tap.pointerId) return false;
    if (!reading || editing || settingsOpen || bookmarksOpen || navigationOpen || searchOpen || pendingSelection) {
      return false;
    }
    const active = tap.selection();
    if (active && !active.isCollapsed) return false;
    if (Math.hypot(event.clientX - tap.x, event.clientY - tap.y) > 10) return false;
    if (tap.pointerType !== "mouse" && Date.now() - tap.t > 600) return false;
    const hit = tap.resolve(event);
    if (!hit) return false;
    openHighlightMenu(hit.annotation, hit.x, hit.y, tap.pointerType !== "mouse");
    return true;
  }

  function onGestureDown(event: PointerEvent, g: Omit<ReaderGesture, "x" | "y" | "t" | "target">) {
    if (!isTouchLayout() || readerOptions.mode !== "paged") return;
    if (gestureBlocked(event.target, g.selection())) return;
    if (hasHorizontalScroll(event.target, g.boundary)) return;
    gesture = { x: event.clientX, y: event.clientY, t: Date.now(), target: event.target, ...g };
  }

  function onGestureUp(event: PointerEvent) {
    const g = gesture;
    gesture = null;
    if (!g || !reading || readerOptions.mode !== "paged") return;
    if (gestureBlocked(g.target, g.selection())) return;
    const dx = event.clientX - g.x;
    const dy = event.clientY - g.y;
    const action = classifyPagedGesture(dx, dy, Date.now() - g.t);
    if (action === "next" || action === "prev") {
      stepReader(action === "next" ? 1 : -1);
      return;
    }
    if (action === "tap") {
      const rect = g.rect();
      const localX = event.clientX - rect.left;
      const zone = localX / Math.max(1, rect.width);
      if (zone < 0.25) stepReader(-1);
      else if (zone > 0.75) stepReader(1);
      else toggleChrome();
    }
  }

  function pagedBoundary(): HTMLElement | null {
    if (!reading) return null;
    if (reading.format === "pdf") return pdfPagedHost ?? null;
    if (reading.format === "markdown" || reading.format === "txt") return pagedHost ?? null;
    return null;
  }

  // Chapter transition page: tap/click or swipe in its direction continues, the
  // opposite swipe dismisses it back to the reading position.
  function onTransitionPointerDown(event: PointerEvent) {
    if (!event.isPrimary || !epubTransition) return;
    event.stopPropagation();
    event.preventDefault();
    transitionPress = {
      x: event.clientX,
      y: event.clientY,
      t: Date.now(),
      pointerId: event.pointerId,
    };
  }

  function onTransitionPointerUp(event: PointerEvent) {
    event.stopPropagation();
    const press = transitionPress;
    transitionPress = null;
    const transition = epubTransition;
    if (!press || press.pointerId !== event.pointerId || !transition) return;
    const dx = event.clientX - press.x;
    const dy = event.clientY - press.y;
    if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(dy)) {
      epubTransitionAct(dx < 0 ? 1 : -1);
    } else if (Math.abs(dy) > 40 && Math.abs(dy) > Math.abs(dx)) {
      epubTransitionAct(dy < 0 ? 1 : -1);
    } else if (Math.abs(dx) < 12 && Math.abs(dy) < 12 && Date.now() - press.t < 500) {
      epubTransitionAct(transition.direction === "forward" ? 1 : -1);
    }
  }

  function onTransitionPointerCancel(event: PointerEvent) {
    event.stopPropagation();
    transitionPress = null;
  }

  function onStagePointerDown(event: PointerEvent) {
    if (epubTransition) return;
    const stage = event.currentTarget as HTMLElement;
    beginHighlightTap(event, () => window.getSelection(), resolveStageHighlight);
    const pressX = event.clientX;
    const pressY = event.clientY;
    const pressTarget = event.target;
    scheduleReaderPress(event, () => {
      if (!reading || reading.format === "epub") return;
      openReaderContext(pressX, pressY, true, pressTarget);
    });
    onGestureDown(event, {
      rect: () => stage.getBoundingClientRect(),
      selection: () => window.getSelection(),
      boundary: pagedBoundary() ?? stage,
    });
  }

  function onStagePointerMove(event: PointerEvent) {
    if (epubTransition) return;
    moveReaderPress(event);
  }

  function onStagePointerUp(event: PointerEvent) {
    if (epubTransition) return;
    cancelReaderPress();
    if (endHighlightTap(event)) {
      gesture = null;
      return;
    }
    onGestureUp(event);
  }

  function onWindowPointerUp(event: PointerEvent) {
    if (!gesture) return;
    onGestureUp(event);
  }

  function epubAnnotationAt(view: FoliateView, doc: Document, x: number, y: number): Annotation | null {
    const content = view.renderer?.getContents?.().find((entry) => entry.doc === doc);
    const hit = content?.overlayer?.hitTest?.({ x, y });
    const value = hit?.[0];
    if (typeof value !== "string" || value.startsWith("foliate-search:")) return null;
    for (const annotation of annotations) {
      const locator = parseAnnotationLocator(annotation.locator);
      if (locator?.kind === "epub" && locator.cfi === value) return annotation;
    }
    return null;
  }

  function attachEpubGestures(view: FoliateView, doc: Document, index: number, hash: string) {
    const frame = doc.defaultView?.frameElement as HTMLElement | null;
    const selection = () => doc.getSelection();
    const touchAction = readerOptions.mode === "paged" ? "pan-y" : "";
    for (const element of [doc.documentElement, doc.body]) {
      if (!element) continue;
      if (touchAction) element.style.setProperty("touch-action", touchAction, "important");
      else element.style.removeProperty("touch-action");
    }
    const resolve = (event: PointerEvent) => {
      const annotation = epubAnnotationAt(view, doc, event.clientX, event.clientY);
      if (!annotation) return null;
      const rect = frame?.getBoundingClientRect();
      return { annotation, x: (rect?.left ?? 0) + event.clientX, y: (rect?.top ?? 0) + event.clientY };
    };
    // iframe events carry local coordinates; the menu lives in the parent viewport.
    const contextFor = (x: number, y: number, touch: boolean) => {
      if (reading?.hash !== hash) return;
      cancelReaderPress();
      const annotation = epubAnnotationAt(view, doc, x, y);
      const rect = frame?.getBoundingClientRect();
      const parentX = (rect?.left ?? 0) + x;
      const parentY = (rect?.top ?? 0) + y;
      if (annotation) {
        closeReaderMenu(false);
        openHighlightMenu(annotation, parentX, parentY, touch);
        return;
      }
      const docSelection = doc.getSelection();
      const hasLive =
        !!docSelection &&
        docSelection.rangeCount > 0 &&
        !docSelection.isCollapsed &&
        docSelection.toString().trim().length > 0;
      const live =
        hasLive && reading.format === "epub" ? epubSelectionSnapshot(view, doc, index) : null;
      const activeSelection =
        live ?? (hasLive && pendingSelection?.kind === "epub" ? pendingSelection : null);
      if (live) pendingSelection = live;
      else if (!hasLive && pendingSelection?.kind === "epub") pendingSelection = null;
      openReaderMenu(parentX, parentY, touch, !!activeSelection);
    };
    const down = (event: PointerEvent) => {
      if (!event.isPrimary) return;
      lastPointerType = event.pointerType || "mouse";
      const hadMenu = highlightMenu !== null || readerMenu !== null;
      if (hadMenu) {
        closeHighlightMenu(false);
        closeReaderMenu(false);
        gesture = null;
      }
      beginHighlightTap(event, selection, resolve);
      const pressX = event.clientX;
      const pressY = event.clientY;
      scheduleReaderPress(event, () => contextFor(pressX, pressY, true));
      if (hadMenu) return;
      onGestureDown(event, {
        // The paged iframe spans every page and the paginator scrolls it, so tap
        // coordinates map to the visible slice [start, start + size] instead.
        rect: () => {
          const r = view.renderer;
          if (
            readerOptions.direction === "horizontal" &&
            typeof r?.start === "number" &&
            typeof r?.size === "number" &&
            r.size > 0
          ) {
            return { left: r.start - r.size, width: r.size };
          }
          return frame?.getBoundingClientRect() ?? { left: 0, width: window.innerWidth };
        },
        selection,
        boundary: doc.body,
      });
    };
    const up = (event: PointerEvent) => {
      cancelReaderPress();
      if (endHighlightTap(event)) {
        gesture = null;
        return;
      }
      onGestureUp(event);
    };
    const cancel = () => {
      cancelReaderPress();
      gesture = null;
      highlightTap = null;
    };
    const context = (event: MouseEvent) => {
      event.preventDefault();
      contextFor(event.clientX, event.clientY, lastPointerType !== "mouse");
    };
    const wheel = (event: WheelEvent) => {
      if (reading?.hash !== hash) return;
      epubWheel(view, event);
    };
    let touchStartY = 0;
    const touchStart = (event: TouchEvent) => {
      if (event.touches.length === 1) touchStartY = event.touches[0]?.clientY ?? 0;
    };
    // Native overscroll at an edge emits no scroll events; a continued pull is the cue.
    const touchMove = (event: TouchEvent) => {
      if (readerOptions.mode !== "scroll" || event.touches.length !== 1) return;
      if (epubTransition || epubNavigationBlocked()) return;
      if (performance.now() < epubSettleUntil) return;
      const y = event.touches[0]?.clientY ?? 0;
      const dy = y - touchStartY;
      if (Math.abs(dy) < 40) return;
      const stats = epubScrollStats(view.renderer);
      const index = epubSectionIndex();
      if (!stats || index === null) return;
      const dir: 1 | -1 = dy > 0 ? -1 : 1;
      const atEdge = dir < 0 ? stats.start <= EPUB_TOP_PX : stats.viewSize - stats.end <= EPUB_EDGE_PX;
      if (!atEdge) return;
      const to = adjacentLinearSection(view.book?.sections ?? [], index, dir);
      if (to !== null) showEpubTransition(dir, index, to);
    };
    const scroll = () => {
      if (!isTouchLayout() || readerOptions.mode !== "scroll") return;
      const top = doc.scrollingElement?.scrollTop ?? 0;
      if (top > epubLastScroll + 8) {
        chromeHidden = true;
        clearTimeout(chromeTimer);
      } else if (top < epubLastScroll - 8) {
        pokeChrome();
      }
      epubLastScroll = top;
    };
    doc.addEventListener("pointerdown", down, { passive: true });
    doc.addEventListener("pointermove", moveReaderPress, { passive: true });
    doc.addEventListener("pointerup", up, { passive: true });
    doc.addEventListener("pointercancel", cancel, { passive: true });
    doc.addEventListener("contextmenu", context);
    doc.addEventListener("wheel", wheel, { passive: false });
    doc.addEventListener("touchstart", touchStart, { passive: true });
    doc.addEventListener("touchmove", touchMove, { passive: true });
    doc.addEventListener("scroll", scroll, { passive: true, capture: true });
    epubGestureCleanups.push(() => {
      doc.removeEventListener("pointerdown", down);
      doc.removeEventListener("pointermove", moveReaderPress);
      doc.removeEventListener("pointerup", up);
      doc.removeEventListener("pointercancel", cancel);
      doc.removeEventListener("contextmenu", context);
      doc.removeEventListener("wheel", wheel);
      doc.removeEventListener("touchstart", touchStart);
      doc.removeEventListener("touchmove", touchMove);
      doc.removeEventListener("scroll", scroll, { capture: true });
    });
  }

  // ---------- Progress scrubber ----------

  const scrubValue = $derived(scrubbing ? scrubRatio : readPercent);

  function onScrubInput(event: Event) {
    const value = Number((event.currentTarget as HTMLInputElement).value) / 1000;
    scrubbing = true;
    scrubRatio = value;
  }

  function commitScrub() {
    if (!scrubbing || !reading) return;
    const ratio = scrubRatio;
    scrubbing = false;
    pokeChrome();
    if (reading.format === "epub") {
      readPercent = ratio;
      beginEpubDirectJump();
      void epubView?.goToFraction?.(ratio)?.catch(() => {});
      return;
    }
    if (reading.format === "pdf") {
      if (readerOptions.mode === "paged") {
        void goToPdfPage(Math.max(1, Math.round(ratio * pdfPages)));
      } else if (readerEl) {
        const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
        readerEl.scrollTop = max * ratio;
      }
      return;
    }
    if (readerOptions.mode === "paged") {
      textPageTo(Math.max(1, Math.round(ratio * textPages)));
    } else if (readerEl) {
      const max = Math.max(0, readerEl.scrollHeight - readerEl.clientHeight);
      readerEl.scrollTop = max * ratio;
    }
  }

  const pageCounter = $derived.by(() => {
    if (!reading) return "";
    if (reading.format === "pdf") {
      return `${pdfPage}${pdfShownCount() === 2 ? `–${pdfPage + 1}` : ""} / ${pdfPages || "…"}`;
    }
    if (reading.format === "epub") return formatPercent(scrubValue);
    if (readerOptions.mode === "paged") return `${textPage} / ${textPages}`;
    return formatPercent(scrubValue);
  });

  const visibleNavigationRows = $derived.by(() => {
    const hidden = new Set<string>();
    const rows: NavigationRow[] = [];
    for (const row of navigationRows) {
      if (row.parentKey !== null && (hidden.has(row.parentKey) || !expandedNavigationIds[row.parentKey])) {
        hidden.add(row.key);
        continue;
      }
      rows.push(row);
    }
    return rows;
  });

  const pageJumpAvailable = $derived(
    !!reading &&
      (reading.format === "pdf" ||
        ((reading.format === "markdown" || reading.format === "txt") &&
          readerOptions.mode === "paged")),
  );

  const pageJumpMax = $derived(reading?.format === "pdf" ? pdfPages || 1 : textPages);

  const navigationSubtitle = $derived.by(() => {
    if (!reading) return "";
    if (navigationLoading) return "Loading…";
    const count = navigationRows.length;
    if (reading.format === "txt") return "Plain text";
    if (reading.format === "markdown") {
      return count === 0 ? "No headings" : `${count} ${count === 1 ? "heading" : "headings"}`;
    }
    if (count === 0) return reading.format === "pdf" ? "No outline" : "No table of contents";
    return `${count} ${count === 1 ? "entry" : "entries"}`;
  });

  const searchProgressLabel = $derived.by(() => {
    if (searchPhase !== "running") return "";
    if (searchProgress && searchProgress.total > 0 && searchProgress.done > 0) {
      const unit = reading?.format === "pdf" ? "page" : "section";
      return `Scanning ${unit} ${searchProgress.done} of ${searchProgress.total}…`;
    }
    return reading?.format === "pdf" ? "Scanning pages…" : "Scanning…";
  });

  const searchSubtitle = $derived.by(() => {
    if (!reading) return "";
    if (searchPhase === "running") return "Searching…";
    if (searchPhase === "error") return "Search unavailable";
    if (searchPhase === "done") {
      const count = searchResults.length;
      if (searchCancelled) return "Search cancelled";
      if (searchTruncated) return `First ${count} ${count === 1 ? "match" : "matches"}`;
      return count === 0 ? "No matches" : `${count} ${count === 1 ? "match" : "matches"}`;
    }
    return normalizeSearchQuery(searchQuery).length >= SEARCH_MIN_QUERY
      ? "Searching…"
      : "Find text in this book";
  });

  async function openBook(book: LibraryBook) {
    if (!canRead(book.format)) return;
    exitSelection();
    if (isCloudOnly(book)) {
      // Not on disk yet: fetch it first, then open once the bytes are local.
      void downloadBook(book, true);
      return;
    }
    clearTimeout(saveTimer);
    clearTimeout(epubReloadTimer);
    cancelAnimationFrame(selectionFrame);
    settingsOpen = false;
    sheetBook = null;
    addToCollection = null;
    collectionDialog = null;
    deleteCollectionTarget = null;
    collectionMenu = null;
    editing = false;
    draft = "";
    editError = null;
    annotations = [];
    pendingSelection = null;
    annotationError = null;
    notesOpen = false;
    bookmarks = [];
    bookmarksOpen = false;
    bookmarksLoading = false;
    resetNavigation();
    resetSearch();
    setBookmarkError(null);
    highlightMenu = null;
    highlightTap = null;
    readerMenu = null;
    readerNotice = null;
    confirmRemove = null;
    cancelReaderPress();
    gesture = null;
    epubBuffer = undefined;
    teardownPdf();
    teardownEpub();
    reading = book;
    readerLoading = true;
    readerError = null;
    readerText = "";
    readerHtml = "";
    readPercent = 0;
    chromeHidden = false;
    lastScrollTop = 0;
    epubLastScroll = 0;
    void loadAnnotations(book.hash);
    void loadBookmarks(book.hash);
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

  function closeReader(persist = true) {
    if (reading && persist) {
      clearTimeout(saveTimer);
      void persistProgress(reading.hash, readPercent, currentLocator());
    }
    cancelAnimationFrame(scrollFrame);
    cancelAnimationFrame(selectionFrame);
    clearTimeout(epubReloadTimer);
    clearTimeout(chromeTimer);
    settingsOpen = false;
    editing = false;
    draft = "";
    editError = null;
    epubBuffer = undefined;
    pendingSelection = null;
    annotationError = null;
    notesOpen = false;
    bookmarksOpen = false;
    bookmarksLoading = false;
    resetNavigation();
    resetSearch();
    setBookmarkError(null);
    bookmarks = [];
    highlightMenu = null;
    highlightTap = null;
    readerMenu = null;
    readerNotice = null;
    cancelReaderPress();
    gesture = null;
    annotations = [];
    teardownPdf();
    teardownEpub();
    reading = null;
    readerText = "";
    readerHtml = "";
    readerError = null;
    readerLoading = false;
    chromeHidden = false;
  }

  function onReaderScroll() {
    if (!reading || editing) return;
    cancelAnimationFrame(scrollFrame);
    if (isTouchLayout() && readerOptions.mode === "scroll" && readerEl) {
      const top = readerEl.scrollTop;
      if (top > lastScrollTop + 8) {
        chromeHidden = true;
        clearTimeout(chromeTimer);
      } else if (top < lastScrollTop - 8) {
        pokeChrome();
      }
      lastScrollTop = top;
    }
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

  function applyBookUpdate(updated: LibraryBook) {
    books = books.map((entry) => (entry.hash === updated.hash ? updated : entry));
    if (sheetBook?.hash === updated.hash) sheetBook = updated;
    if (reading?.hash === updated.hash) reading = updated;
  }

  /** Explicit download for a cloud-only row; opens the reader afterwards when asked. */
  async function downloadBook(book: LibraryBook, openAfter = false): Promise<boolean> {
    if (downloadingHashes[book.hash]) return false;
    downloadingHashes = { ...downloadingHashes, [book.hash]: true };
    error = null;
    if (downloadError?.hash === book.hash) downloadError = null;
    try {
      const updated = await invoke<LibraryBook>("download_book", { hash: book.hash });
      const merged: LibraryBook = { ...book, ...updated, downloaded: true };
      applyBookUpdate(merged);
      scheduleSync(600);
      flashStatus(`Downloaded “${titleFromPath(merged.path)}” — available offline.`);
      if (openAfter) void openBook(merged);
      return true;
    } catch (cause) {
      const message = `Could not download “${titleFromPath(book.path)}”: ${String(cause)}`;
      error = message;
      downloadError = { hash: book.hash, message };
      return false;
    } finally {
      const next = { ...downloadingHashes };
      delete next[book.hash];
      downloadingHashes = next;
    }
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

  // ---------- Multi-select ----------

  function enterSelection(initial?: LibraryBook) {
    if (navSection === "continue" || (navSection === "collections" && activeCollectionId === null)) {
      navSection = "library";
      activeCollectionId = null;
      clearFilters();
    }
    closeBookMenu(false);
    sheetBook = null;
    addToCollection = null;
    confirmRemove = null;
    selectedHash = null;
    selectedHashes = initial ? [initial.hash] : [];
    selecting = true;
  }

  function exitSelection() {
    selecting = false;
    selectedHashes = [];
    confirmBulkDelete = false;
  }

  function selectMultipleFromSheet(book: LibraryBook) {
    enterSelection(book);
  }

  function selectMultipleFromMenu(book: LibraryBook) {
    closeBookMenu(false);
    enterSelection(book);
  }

  function toggleAllVisible() {
    selectedHashes = toggleAllHashes(selectedHashes, visible);
  }

  async function shareSelected() {
    if (sharingSelected) return;
    const hashes = shareableHashes(books, selectedHashes);
    if (hashes.length === 0) {
      if (selectedHashes.length > 0) {
        flashStatus("Download the selected books first to share them.");
      }
      return;
    }
    sharingSelected = true;
    error = null;
    try {
      const count = await invoke<number>("share_books", { hashes });
      exitSelection();
      flashStatus(`Shared ${plural(count, "book")}.`);
    } catch (cause) {
      error = String(cause);
    } finally {
      sharingSelected = false;
    }
  }

  async function shareBook(book: LibraryBook) {
    if (sharingBook) return;
    sharingBook = book.hash;
    error = null;
    shareError = null;
    try {
      await invoke<number>("share_books", { hashes: [book.hash] });
      flashStatus(`Shared ${titleFromPath(book.path)}.`);
    } catch (cause) {
      shareError = String(cause);
      error = String(cause);
    } finally {
      sharingBook = null;
    }
  }

  function shareFromBookMenu(book: LibraryBook) {
    closeBookMenu(false);
    void shareBook(book);
  }

  function openBookSheet(book: LibraryBook) {
    confirmRemove = null;
    shareError = null;
    if (downloadError?.hash !== book.hash) downloadError = null;
    sheetBook = book;
    void tick().then(() => {
      const read = document.querySelector<HTMLButtonElement>(".book-sheet .read-button");
      (read ?? document.querySelector<HTMLButtonElement>(".book-sheet .icon-button"))?.focus();
    });
  }

  // Touch / phone-width: one tap opens the book-plate sheet. Desktop keeps select.
  function onBookTap(book: LibraryBook) {
    if (performance.now() < suppressClickUntil) return;
    if (selecting) {
      selectedHashes = toggleHashed(selectedHashes, book.hash);
      return;
    }
    if (isTouchLayout()) {
      openBookSheet(book);
    } else {
      selectBook(book.hash);
    }
  }

  // Double-click reads on desktop only; on touch the sheet's Read button is the path.
  function onBookOpen(book: LibraryBook) {
    if (selecting) return;
    if (!isTouchLayout()) void openBook(book);
  }

  // ---------- In-app book menu (replaces the browser/WebView context menu) ----------

  const HIGHLIGHT_MENU_MARGIN = 8;
  let highlightMenuReturnFocus: HTMLElement | null = null;

  function openHighlightMenu(annotation: Annotation, x: number, y: number, touch: boolean) {
    closeReaderMenu(false);
    highlightMenuReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    highlightMenu = { annotation, x, y, touch };
    void tick().then(() => {
      if (!highlightMenu) return;
      if (!highlightMenu.touch && highlightMenuEl) {
        const rect = highlightMenuEl.getBoundingClientRect();
        const left = Math.max(
          HIGHLIGHT_MENU_MARGIN,
          Math.min(x - rect.width / 2, window.innerWidth - rect.width - HIGHLIGHT_MENU_MARGIN),
        );
        let top = y - rect.height - 12;
        if (top < HIGHLIGHT_MENU_MARGIN) {
          top = Math.min(window.innerHeight - rect.height - HIGHLIGHT_MENU_MARGIN, y + 12);
        }
        top = Math.max(HIGHLIGHT_MENU_MARGIN, top);
        if (left !== highlightMenu.x || top !== highlightMenu.y) {
          highlightMenu = { ...highlightMenu, x: left, y: top };
        }
      }
      highlightMenuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    });
  }

  function closeHighlightMenu(restoreFocus = true) {
    if (!highlightMenu) return;
    highlightMenu = null;
    const previous = highlightMenuReturnFocus;
    highlightMenuReturnFocus = null;
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function removeHighlightFromMenu() {
    const annotation = highlightMenu?.annotation;
    closeHighlightMenu(false);
    if (annotation) void deleteAnnotation(annotation);
  }

  function openNotesFromHighlight() {
    const id = highlightMenu?.annotation.id;
    closeHighlightMenu(false);
    notesOpen = true;
    if (!id) return;
    void tick().then(() => {
      const input = document.querySelector<HTMLTextAreaElement>(
        `.notes-panel textarea[data-note-id="${id}"]`,
      );
      input?.closest(".note-card")?.scrollIntoView({ block: "nearest" });
    });
  }

  // ---------- Reader context menu (replaces the WebView menu for PDF/EPUB/MD/TXT) ----------

  const READER_MENU_W = 212;
  const READER_MENU_MARGIN = 8;
  const READER_PRESS_MS = 550;
  let readerMenuReturnFocus: HTMLElement | null = null;
  let readerPress: { timer: ReturnType<typeof setTimeout>; x: number; y: number; pointerId: number } | null =
    null;

  function flashReaderNotice(message: string) {
    readerNotice = message;
    clearTimeout(readerNoticeTimer);
    readerNoticeTimer = setTimeout(() => {
      readerNotice = null;
    }, 2500);
  }

  function openReaderMenu(x: number, y: number, touch: boolean, hasSelection: boolean) {
    cancelReaderPress();
    closeBookMenu(false);
    closeCollectionMenu(false);
    highlightMenu = null;
    readerMenuReturnFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!touch) {
      y = Math.min(y, window.innerHeight - (hasSelection ? 310 : 250));
    }
    readerMenu = {
      x: Math.max(READER_MENU_MARGIN, Math.min(x, window.innerWidth - READER_MENU_W - READER_MENU_MARGIN)),
      y: Math.max(READER_MENU_MARGIN, y),
      touch,
      hasSelection,
    };
    void tick().then(() => {
      if (!readerMenu) return;
      if (!readerMenu.touch && readerMenuEl) {
        const rect = readerMenuEl.getBoundingClientRect();
        const left = Math.max(
          READER_MENU_MARGIN,
          Math.min(readerMenu.x, window.innerWidth - rect.width - READER_MENU_MARGIN),
        );
        let top = readerMenu.y;
        if (top + rect.height > window.innerHeight - READER_MENU_MARGIN) {
          top = readerMenu.y - rect.height;
        }
        top = Math.max(
          READER_MENU_MARGIN,
          Math.min(top, window.innerHeight - rect.height - READER_MENU_MARGIN),
        );
        if (left !== readerMenu.x || top !== readerMenu.y) {
          readerMenu = { ...readerMenu, x: left, y: top };
        }
      }
      readerMenuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    });
  }

  function closeReaderMenu(restoreFocus = true) {
    if (!readerMenu) return;
    readerMenu = null;
    const previous = readerMenuReturnFocus;
    readerMenuReturnFocus = null;
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function onReaderMenuKeydown(event: KeyboardEvent) {
    onMenuKeydown(event, readerMenuEl);
  }

  function cancelReaderPress() {
    if (readerPress) clearTimeout(readerPress.timer);
    readerPress = null;
  }

  /** Touch fallback: WebViews do not always fire contextmenu on long-press. */
  function scheduleReaderPress(event: PointerEvent, fire: () => void) {
    cancelReaderPress();
    if (event.pointerType === "mouse" || !event.isPrimary || editing) return;
    const x = event.clientX;
    const y = event.clientY;
    const pointerId = event.pointerId;
    const timer = setTimeout(() => {
      readerPress = null;
      if (!reading || editing || navigationOpen || searchOpen || highlightMenu || readerMenu) return;
      gesture = null;
      highlightTap = null;
      fire();
    }, READER_PRESS_MS);
    readerPress = { timer, x, y, pointerId };
  }

  function moveReaderPress(event: PointerEvent) {
    if (!readerPress || event.pointerId !== readerPress.pointerId) return;
    if (Math.hypot(event.clientX - readerPress.x, event.clientY - readerPress.y) > 10) {
      cancelReaderPress();
    }
  }

  /**
   * Current selection across the reader (window for MD/TXT/PDF, iframe docs for EPUB).
   * `hasLive` says whether a selection still exists, so a stale pendingSelection is not reused.
   */
  function captureReaderSelection(): { selection: PendingSelection | null; hasLive: boolean } {
    if (!reading || editing) return { selection: null, hasLive: false };
    if (reading.format === "pdf") {
      const selection = pdfSelectionSnapshot();
      return { selection, hasLive: selection !== null };
    }
    if (reading.format === "markdown" || reading.format === "txt") {
      const selection = textSelectionSnapshot();
      return { selection, hasLive: selection !== null };
    }
    if (reading.format === "epub" && epubView) {
      for (const content of epubView.renderer?.getContents?.() ?? []) {
        if (!content.doc) continue;
        const docSelection = content.doc.getSelection();
        const hasLive =
          !!docSelection &&
          docSelection.rangeCount > 0 &&
          !docSelection.isCollapsed &&
          docSelection.toString().trim().length > 0;
        if (!hasLive) continue;
        const index = typeof content.index === "number" ? content.index : 0;
        return { selection: epubSelectionSnapshot(epubView, content.doc, index), hasLive };
      }
    }
    return { selection: null, hasLive: false };
  }

  function readerSelectedText(): string {
    if (reading?.format === "epub") {
      for (const content of epubView?.renderer?.getContents?.() ?? []) {
        const text = content.doc?.getSelection()?.toString() ?? "";
        if (text.trim()) return text;
      }
    }
    return window.getSelection()?.toString() ?? "";
  }

  async function copyText(text: string): Promise<boolean> {
    if (!text) return false;
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // clipboard API unavailable/denied: fall back to execCommand.
    }
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.top = "-1000px";
      area.style.opacity = "0";
      document.body.append(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      return ok;
    } catch {
      return false;
    }
  }

  function readerHighlightAt(x: number, y: number, target: EventTarget | null): Annotation | null {
    if (!reading || editing) return null;
    if (reading.format === "pdf") return pdfAnnotationAt(x, y);
    if (reading.format === "markdown" || reading.format === "txt") return markAnnotation(target);
    return null;
  }

  /** Shared entry point for window-level right-clicks inside the reader. */
  function openReaderContext(x: number, y: number, touch: boolean, target: EventTarget | null) {
    if (!reading || navigationOpen || searchOpen) return;
    cancelReaderPress();
    const highlight = readerHighlightAt(x, y, target);
    if (highlight) {
      closeReaderMenu(false);
      openHighlightMenu(highlight, x, y, touch);
      return;
    }
    const { selection: live, hasLive } = captureReaderSelection();
    const selection = live ?? (hasLive ? pendingSelection : null);
    if (live) pendingSelection = live;
    else if (!hasLive && pendingSelection) pendingSelection = null;
    openReaderMenu(x, y, touch, !!selection);
  }

  function onReaderMenuHighlight(note: boolean) {
    closeReaderMenu(false);
    void createAnnotation(note);
  }

  async function onReaderMenuCopy() {
    const text = readerSelectedText().trim() ? readerSelectedText() : (pendingSelection?.quote ?? "");
    closeReaderMenu(false);
    const ok = await copyText(text);
    flashReaderNotice(ok ? "Copied to clipboard." : "Could not copy to the clipboard.");
  }

  function onReaderMenuToggleBookmark() {
    closeReaderMenu(false);
    void toggleBookmark();
  }

  function onReaderMenuOpenBookmarks() {
    closeReaderMenu(false);
    closeNavigation(false);
    closeSearch(false);
    bookmarksOpen = true;
    notesOpen = false;
    pokeChrome();
  }

  function onReaderMenuOpenNotes() {
    closeReaderMenu(false);
    closeNavigation(false);
    closeSearch(false);
    notesOpen = true;
    bookmarksOpen = false;
  }

  function onReaderMenuOpenSettings() {
    closeReaderMenu(false);
    closeNavigation(false);
    closeSearch(false);
    settingsOpen = true;
  }

  function onReaderMenuSearch() {
    closeReaderMenu(false);
    openSearch(null, !isTouchLayout());
  }

  function onReaderMenuRemove() {
    closeReaderMenu(false);
    if (reading) confirmRemove = reading.hash;
  }

  function onReaderMenuBack() {
    closeReaderMenu(false);
    closeReader();
  }

  const LONG_PRESS_MS = 450;
  const BOOK_MENU_W = 220;
  const BOOK_MENU_H = 340;
  const BOOK_MENU_MARGIN = 8;
  let bookMenuReturnFocus: HTMLElement | null = null;
  let lastPointerType = "mouse";
  let suppressClickUntil = 0;
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  let pressBook: LibraryBook | null = null;
  let pressOrigin = { x: 0, y: 0 };
  let pressFired = false;

  function openBookMenu(book: LibraryBook, x: number, y: number, touch: boolean) {
    if (selecting) return;
    bookMenuReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (touch) {
      bookMenu = { book, x: 0, y: 0, touch: true };
    } else {
      bookMenu = {
        book,
        x: Math.max(BOOK_MENU_MARGIN, Math.min(x, window.innerWidth - BOOK_MENU_W - BOOK_MENU_MARGIN)),
        y: Math.max(BOOK_MENU_MARGIN, Math.min(y, window.innerHeight - BOOK_MENU_H - BOOK_MENU_MARGIN)),
        touch: false,
      };
    }
    void tick().then(() => {
      if (bookMenu) bookMenuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    });
  }

  function closeBookMenu(restoreFocus = true) {
    if (!bookMenu) return;
    bookMenu = null;
    const previous = bookMenuReturnFocus;
    bookMenuReturnFocus = null;
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function onBookContextMenu(event: MouseEvent, book: LibraryBook) {
    event.preventDefault();
    if (selecting) {
      // Long-press already toggled on its timer; don't toggle twice for one gesture.
      if (performance.now() >= suppressClickUntil) {
        selectedHashes = toggleHashed(selectedHashes, book.hash);
      }
      return;
    }
    if (lastPointerType !== "mouse") {
      openBookMenu(book, 0, 0, true);
      return;
    }
    let x = event.clientX;
    let y = event.clientY;
    // Keyboard-invoked context menu (Menu key / Shift+F10) has no pointer position.
    if (x === 0 && y === 0 && event.currentTarget instanceof HTMLElement) {
      const rect = event.currentTarget.getBoundingClientRect();
      x = rect.left + rect.width / 2;
      y = rect.top + rect.height / 2;
    }
    openBookMenu(book, x, y, false);
  }

  function startBookPress(event: PointerEvent, book: LibraryBook) {
    if (event.pointerType === "mouse" || !event.isPrimary) return;
    cancelBookPress();
    pressBook = book;
    pressOrigin = { x: event.clientX, y: event.clientY };
    pressTimer = setTimeout(() => {
      pressTimer = undefined;
      const target = pressBook;
      pressBook = null;
      if (!target) return;
      pressFired = true;
      suppressClickUntil = performance.now() + 900;
      if (selecting) {
        selectedHashes = toggleHashed(selectedHashes, target.hash);
      } else {
        openBookMenu(target, 0, 0, true);
      }
    }, LONG_PRESS_MS);
    // A scroll gesture means the finger is moving the page, not pressing a book.
    window.addEventListener("scroll", cancelBookPress, { capture: true, once: true, passive: true });
  }

  function moveBookPress(event: PointerEvent) {
    if (!pressTimer) return;
    if (Math.hypot(event.clientX - pressOrigin.x, event.clientY - pressOrigin.y) > 10) cancelBookPress();
  }

  function endBookPress() {
    if (pressFired) suppressClickUntil = performance.now() + 600;
    cancelBookPress();
  }

  function cancelBookPress() {
    if (pressTimer !== undefined) clearTimeout(pressTimer);
    pressTimer = undefined;
    pressBook = null;
    pressFired = false;
  }

  function onMenuKeydown(event: KeyboardEvent, menuEl: HTMLElement | null) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp" && event.key !== "Home" && event.key !== "End") return;
    const items = [...(menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];
    if (items.length === 0) return;
    event.preventDefault();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const next =
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? items.length - 1
          : event.key === "ArrowDown"
            ? (current + 1) % items.length
            : (current - 1 + items.length) % items.length;
    items[next].focus();
  }

  function onBookMenuKeydown(event: KeyboardEvent) {
    onMenuKeydown(event, bookMenuEl);
  }

  function onHighlightMenuKeydown(event: KeyboardEvent) {
    onMenuKeydown(event, highlightMenuEl);
  }

  function readFromBookMenu(book: LibraryBook) {
    closeBookMenu(false);
    void openBook(book);
  }

  function detailsFromBookMenu(book: LibraryBook) {
    closeBookMenu(false);
    openBookSheet(book);
  }

  function collectionsFromBookMenu(book: LibraryBook) {
    closeBookMenu(false);
    openAddToCollection(book);
  }

  function removeFromBookMenu(book: LibraryBook) {
    closeBookMenu(false);
    openBookSheet(book);
    confirmRemove = book.hash;
  }

  // Suppress the native WebView menu everywhere except text-entry fields and editable
  // regions; inside the reader the in-app menu replaces it for PDF/EPUB/MD/TXT content.
  function onContextMenu(event: MouseEvent) {
    const target = event.target as Element | null;
    if (isNativeMenuTarget(target)) return;
    event.preventDefault();
    if (!reading) return;
    openReaderContext(
      event.clientX,
      event.clientY,
      lastPointerType !== "mouse" && isTouchLayout(),
      event.target,
    );
  }

  function onWindowPointerDown(event: PointerEvent) {
    lastPointerType = event.pointerType || "mouse";
    const target = event.target as Element | null;
    if (collectionMenu && !target?.closest?.(".collection-menu")) {
      closeCollectionMenu(false);
      // This press only dismissed the menu; don't also trigger the row underneath.
      suppressClickUntil = performance.now() + 250;
    }
    if (bookMenu && !target?.closest?.(".book-menu")) {
      closeBookMenu(false);
      // This press only dismissed the menu; don't also trigger the book underneath.
      suppressClickUntil = performance.now() + 250;
    }
    if (highlightMenu && !target?.closest?.(".highlight-menu")) {
      closeHighlightMenu(false);
      // The dismissing press must not also turn a page or toggle chrome.
      gesture = null;
    }
    if (readerMenu && !target?.closest?.(".reader-menu")) {
      closeReaderMenu(false);
      // The dismissing press must not also turn a page or toggle chrome.
      gesture = null;
    }
  }

  function readFromSheet() {
    const book = sheetBook;
    if (!book) return;
    if (isCloudOnly(book)) {
      // Download first; openBook() closes the sheet once the file is local.
      void downloadBook(book, true);
      return;
    }
    sheetBook = null;
    confirmRemove = null;
    void openBook(book);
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
      if (summary.imported > 0) scheduleSync(600);
      if (summary.imported === 0) {
        flashStatus(
          summary.alreadyPresent > 0
            ? `Nothing new — ${plural(summary.alreadyPresent, "book")} already in your library.`
            : "No supported books among the selected files.",
        );
      } else {
        const already = summary.alreadyPresent ? ` · ${summary.alreadyPresent} already present` : "";
        flashStatus(`Added ${plural(summary.imported, "book")}${already}.`);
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
      collectionBooks = collectionBooks.filter((entry) => entry.hash !== book.hash);
      if (progress[book.hash] !== undefined) {
        const next = { ...progress };
        delete next[book.hash];
        progress = next;
      }
      if (progressUpdatedAt[book.hash] !== undefined) {
        const stamps = { ...progressUpdatedAt };
        delete stamps[book.hash];
        progressUpdatedAt = stamps;
      }
      if (selectedHash === book.hash) selectedHash = null;
      if (sheetBook?.hash === book.hash) sheetBook = null;
      if (reading?.hash === book.hash) closeReader(false);
      confirmRemove = null;
      scheduleSync(600);
      flashStatus(`Removed “${titleFromPath(book.path)}”. The file is still on disk.`);
    } catch (cause) {
      error = `Could not remove book: ${String(cause)}`;
    } finally {
      removing = null;
    }
  }

  function closeBulkDelete() {
    if (bulkBusy) return;
    confirmBulkDelete = false;
  }

  async function confirmDeleteSelected() {
    if (bulkBusy) return;
    const hashes = [...selectedHashes];
    if (hashes.length === 0) return;
    bulkBusy = true;
    error = null;
    let removed = 0;
    let failed = 0;
    const removedHashes = new Set<string>();
    for (const hash of hashes) {
      try {
        await invoke<boolean>("remove_book", { hash });
        removedHashes.add(hash);
        removed += 1;
      } catch {
        failed += 1;
      }
    }
    if (removedHashes.size > 0) {
      books = books.filter((entry) => !removedHashes.has(entry.hash));
      collectionBooks = collectionBooks.filter((entry) => !removedHashes.has(entry.hash));
      const nextProgress = { ...progress };
      const nextStamps = { ...progressUpdatedAt };
      for (const hash of removedHashes) {
        delete nextProgress[hash];
        delete nextStamps[hash];
      }
      progress = nextProgress;
      progressUpdatedAt = nextStamps;
      if (selectedHash && removedHashes.has(selectedHash)) selectedHash = null;
      if (sheetBook && removedHashes.has(sheetBook.hash)) sheetBook = null;
      if (confirmRemove && removedHashes.has(confirmRemove)) confirmRemove = null;
      if (reading && removedHashes.has(reading.hash)) closeReader(false);
      scheduleSync(600);
    }
    bulkBusy = false;
    exitSelection();
    if (failed > 0) {
      status = null;
      error =
        removed > 0
          ? `Deleted ${plural(removed, "book")}, but ${plural(failed, "book")} could not be deleted.`
          : `Could not delete the selected books (${plural(failed, "book")} failed).`;
    } else {
      flashStatus(`Deleted ${plural(removed, "book")}.`);
    }
  }

  // ---------- Collections ----------

  const COLLECTION_MENU_W = 212;
  const COLLECTION_MENU_H = 150;
  const COLLECTION_MENU_MARGIN = 8;
  let collectionMenuReturnFocus: HTMLElement | null = null;
  let collectionDialogReturnFocus: HTMLElement | null = null;
  let addToCollectionReturnFocus: HTMLElement | null = null;

  function openLibrary() {
    navSection = "library";
    activeCollectionId = null;
    selectedHash = null;
    confirmRemove = null;
    exitSelection();
  }

  function openCollections() {
    navSection = "collections";
    activeCollectionId = null;
    selectedHash = null;
    confirmRemove = null;
    exitSelection();
    clearFilters();
  }

  function openContinue() {
    navSection = "continue";
    selectedHash = null;
    confirmRemove = null;
    exitSelection();
  }

  function selectCollection(id: string | null) {
    if (performance.now() < suppressClickUntil) return;
    activeCollectionId = id;
    navSection = "collections";
    selectedHash = null;
    confirmRemove = null;
    exitSelection();
    clearFilters();
  }

  function toggleCollectionExpanded(id: string) {
    if (performance.now() < suppressClickUntil) return;
    expandedCollections = { ...expandedCollections, [id]: !expandedCollections[id] };
  }

  function openCollectionMenu(event: MouseEvent, target: Collection) {
    const anchor = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    collectionMenuReturnFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (anchor) {
      const rect = anchor.getBoundingClientRect();
      collectionMenu = {
        collection: target,
        x: Math.max(
          COLLECTION_MENU_MARGIN,
          Math.min(
            rect.right - COLLECTION_MENU_W,
            window.innerWidth - COLLECTION_MENU_W - COLLECTION_MENU_MARGIN,
          ),
        ),
        y: Math.max(
          COLLECTION_MENU_MARGIN,
          Math.min(
            rect.bottom + 4,
            window.innerHeight - COLLECTION_MENU_H - COLLECTION_MENU_MARGIN,
          ),
        ),
      };
    } else {
      collectionMenu = { collection: target, x: COLLECTION_MENU_MARGIN, y: COLLECTION_MENU_MARGIN };
    }
    void tick().then(() => {
      if (collectionMenu) {
        collectionMenuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
      }
    });
  }

  function closeCollectionMenu(restoreFocus = true) {
    if (!collectionMenu) return;
    collectionMenu = null;
    const previous = collectionMenuReturnFocus;
    collectionMenuReturnFocus = null;
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function onCollectionMenuKeydown(event: KeyboardEvent) {
    onMenuKeydown(event, collectionMenuEl);
  }

  function openCollectionDialog(options: {
    mode: "create" | "rename";
    id?: string;
    parentId: string | null;
    name?: string;
  }) {
    collectionDialogReturnFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    collectionDialogName = options.name ?? "";
    collectionDialog = {
      mode: options.mode,
      id: options.id ?? null,
      parentId: options.parentId,
      error: null,
      busy: false,
    };
    void tick().then(() => {
      collectionInputEl?.focus();
      collectionInputEl?.select();
    });
  }

  function closeCollectionDialog(restoreFocus = true) {
    if (!collectionDialog) return;
    const previous = collectionDialogReturnFocus;
    collectionDialogReturnFocus = null;
    collectionDialog = null;
    collectionDialogName = "";
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function newSubfolderFromMenu(collection: Collection) {
    closeCollectionMenu(false);
    expandedCollections = { ...expandedCollections, [collection.id]: true };
    openCollectionDialog({ mode: "create", parentId: collection.id });
  }

  function renameCollectionFromMenu(collection: Collection) {
    closeCollectionMenu(false);
    openCollectionDialog({
      mode: "rename",
      id: collection.id,
      parentId: collection.parentId,
      name: collection.name,
    });
  }

  function deleteCollectionFromMenu(collection: Collection) {
    closeCollectionMenu(false);
    deleteCollectionTarget = collection;
  }

  async function submitCollectionDialog() {
    const dialog = collectionDialog;
    if (!dialog || dialog.busy) return;
    const name = collectionDialogName.trim();
    if (name.length === 0) {
      collectionDialog = { ...dialog, error: "Give this folder a name." };
      return;
    }
    if (name.length > 200) {
      collectionDialog = { ...dialog, error: "Folder names can be at most 200 characters." };
      return;
    }
    collectionDialog = { ...dialog, busy: true, error: null };
    try {
      if (dialog.mode === "create") {
        const created = await invoke<Collection>("create_collection", {
          name,
          parentId: dialog.parentId,
        });
        collections = [...collections, created];
        if (dialog.parentId) {
          expandedCollections = { ...expandedCollections, [dialog.parentId]: true };
        }
      } else if (dialog.id) {
        const renamed = await invoke<boolean>("rename_collection", { id: dialog.id, name });
        if (!renamed) throw new Error("this folder no longer exists");
        collections = collections.map((item) =>
          item.id === dialog.id ? { ...item, name } : item,
        );
      }
      scheduleSync(800);
      closeCollectionDialog();
    } catch (cause) {
      if (collectionDialog) {
        collectionDialog = { ...collectionDialog, busy: false, error: String(cause) };
      }
    }
  }

  async function confirmDeleteCollection() {
    const target = deleteCollectionTarget;
    if (!target || deletingCollection) return;
    deletingCollection = true;
    const removedIds = new Set([target.id, ...collectionDescendantIds(collectionTree, target.id)]);
    try {
      await invoke<boolean>("delete_collection", { id: target.id });
      collections = collections.filter((item) => !removedIds.has(item.id));
      collectionBooks = collectionBooks.filter((entry) => !removedIds.has(entry.collectionId));
      if (activeCollectionId && removedIds.has(activeCollectionId)) activeCollectionId = null;
      deleteCollectionTarget = null;
      await reloadCollectionBooks();
      scheduleSync(800);
      flashStatus(`Deleted “${target.name}”. Books stay in your library.`);
    } catch (cause) {
      deleteCollectionTarget = null;
      error = `Could not delete folder: ${String(cause)}`;
    } finally {
      deletingCollection = false;
    }
  }

  function openAddToCollection(book: LibraryBook) {
    addToCollectionReturnFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    addToCollection = book;
    addToCollectionError = null;
    void tick().then(() => {
      if (!addToCollection) return;
      const first = document.querySelector<HTMLInputElement>(
        ".add-to-collection-sheet input[type='checkbox']",
      );
      if (first) first.focus();
      else document.querySelector<HTMLButtonElement>(".add-to-collection-sheet .icon-button")?.focus();
    });
  }

  function closeAddToCollection(restoreFocus = true) {
    if (!addToCollection) return;
    addToCollection = null;
    addToCollectionError = null;
    const previous = addToCollectionReturnFocus;
    addToCollectionReturnFocus = null;
    if (restoreFocus && previous?.isConnected) void tick().then(() => previous.focus());
  }

  function bookInCollection(collectionId: string, hash: string): boolean {
    return collectionBooks.some(
      (entry) => entry.collectionId === collectionId && entry.hash === hash,
    );
  }

  async function toggleBookInCollection(collectionId: string, hash: string) {
    if (collectionMembershipBusy) return;
    collectionMembershipBusy = collectionId;
    addToCollectionError = null;
    try {
      if (bookInCollection(collectionId, hash)) {
        await invoke<boolean>("remove_book_from_collection", { collectionId, hash });
      } else {
        await invoke("add_book_to_collection", { collectionId, hash });
      }
      await reloadCollectionBooks();
      scheduleSync(800);
    } catch (cause) {
      addToCollectionError = `Could not update collection: ${String(cause)}`;
    } finally {
      collectionMembershipBusy = null;
    }
  }

  /** Drop a book from the folder currently being viewed (book menu / book sheet). */
  async function removeBookFromActiveCollection(book: LibraryBook) {
    const collectionId = activeCollectionId;
    if (!collectionId || collectionMembershipBusy) return;
    collectionMembershipBusy = collectionId;
    addToCollectionError = null;
    try {
      await invoke<boolean>("remove_book_from_collection", { collectionId, hash: book.hash });
      await reloadCollectionBooks();
      scheduleSync(800);
      flashStatus(
        `Removed “${titleFromPath(book.path)}” from ${activeCollection?.name ?? "folder"}.`,
      );
    } catch (cause) {
      error = `Could not update collection: ${String(cause)}`;
    } finally {
      collectionMembershipBusy = null;
    }
  }

  function removeFromActiveCollectionFromMenu(book: LibraryBook) {
    closeBookMenu(false);
    void removeBookFromActiveCollection(book);
  }

  function bookCollectionPaths(hash: string): string[] {
    const ids = new Set(
      collectionBooks.filter((entry) => entry.hash === hash).map((entry) => entry.collectionId),
    );
    if (ids.size === 0) return [];
    return flatCollections
      .filter((item) => ids.has(item.collection.id))
      .map((item) =>
        collectionPath(collections, item.collection.id)
          .map((entry) => entry.name)
          .join(" / "),
      );
  }

  function clearFilters() {
    query = "";
    formatFilter = "all";
  }

  /** Dismiss the topmost transient layer. Returns false at the library root. */
  function handleBack(): boolean {
    if (collectionDialog) {
      closeCollectionDialog();
      return true;
    }
    if (deleteCollectionTarget) {
      deleteCollectionTarget = null;
      return true;
    }
    if (confirmBulkDelete) {
      closeBulkDelete();
      return true;
    }
    if (collectionMenu) {
      closeCollectionMenu();
      return true;
    }
    if (addToCollection) {
      closeAddToCollection();
      return true;
    }
    if (bookMenu) {
      closeBookMenu();
      return true;
    }
    if (highlightMenu) {
      closeHighlightMenu();
      return true;
    }
    if (readerMenu) {
      closeReaderMenu();
      return true;
    }
    if (pendingSelection) {
      pendingSelection = null;
      clearSelectionEverywhere();
      return true;
    }
    if (epubTransition) {
      cancelEpubTransition();
      return true;
    }
    if (settingsOpen) {
      settingsOpen = false;
      return true;
    }
    if (navigationOpen) {
      closeNavigation();
      return true;
    }
    if (searchOpen) {
      closeSearch();
      return true;
    }
    if (notesOpen) {
      notesOpen = false;
      return true;
    }
    if (bookmarksOpen) {
      bookmarksOpen = false;
      return true;
    }
    if (settingsSheetOpen) {
      settingsSheetOpen = false;
      return true;
    }
    if (sheetBook) {
      sheetBook = null;
      confirmRemove = null;
      return true;
    }
    if (confirmRemove) {
      confirmRemove = null;
      return true;
    }
    if (syncOpen) {
      closeSync();
      return true;
    }
    if (selecting) {
      exitSelection();
      return true;
    }
    if (reading) {
      closeReader();
      return true;
    }
    if (mobileSearchOpen) {
      mobileSearchOpen = false;
      return true;
    }
    if (query || formatFilter !== "all") {
      clearFilters();
      return true;
    }
    if (selectedHash) {
      selectedHash = null;
      return true;
    }
    if (navSection === "collections") {
      if (activeCollectionId) {
        activeCollectionId = null;
        confirmRemove = null;
        clearFilters();
      } else {
        openLibrary();
      }
      return true;
    }
    return false;
  }

  function onKeydown(event: KeyboardEvent) {
    if (highlightMenu && event.key !== "Escape") {
      const target = event.target instanceof Node ? event.target : null;
      if (!target || !highlightMenuEl?.contains(target)) closeHighlightMenu(false);
    }
    if (readerMenu && event.key !== "Escape") {
      const target = event.target instanceof Node ? event.target : null;
      if (!target || !readerMenuEl?.contains(target)) closeReaderMenu(false);
    }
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
      handleBack();
      return;
    }
    const typingOutsideSearch =
      isNativeMenuTarget(event.target) &&
      !(event.target instanceof Element && event.target.closest(".reader-search-panel"));
    if (
      reading &&
      !editing &&
      !typingOutsideSearch &&
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      event.key.toLowerCase() === "f"
    ) {
      event.preventDefault();
      if (searchOpen) {
        searchInputEl?.focus();
        searchInputEl?.select();
      } else {
        openSearch(null, true);
      }
      return;
    }
    if (navigationOpen) return;
    if (searchOpen) return;
    if (isInteractiveTarget(event.target)) return;
    if (reading?.format === "epub" && epubTransition) {
      if (!event.shiftKey) {
        if (
          event.key === "ArrowDown" ||
          event.key === "ArrowRight" ||
          event.key === "PageDown" ||
          event.key === " " ||
          event.key === "Enter"
        ) {
          event.preventDefault();
          epubTransitionAct(1);
        } else if (
          event.key === "ArrowUp" ||
          event.key === "ArrowLeft" ||
          event.key === "PageUp"
        ) {
          event.preventDefault();
          epubTransitionAct(-1);
        }
      }
      return;
    }
    if (!reading && ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k")) {
      event.preventDefault();
      mobileSearchOpen = true;
      void tick().then(() => searchEl?.focus());
      return;
    }
    if (!reading && event.key === "/") {
      event.preventDefault();
      mobileSearchOpen = true;
      void tick().then(() => searchEl?.focus());
      return;
    }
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
        const scrollMode = readerOptions.mode === "scroll";
        if (!event.shiftKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
          event.preventDefault();
          if (scrollMode) scrollReaderBy(event.key === "ArrowDown" ? 1 : -1);
          else pdfStep(event.key === "ArrowDown" ? 1 : -1);
        } else if (!event.shiftKey && (event.key === "ArrowLeft" || event.key === "PageUp")) {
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
        if (
          !event.shiftKey &&
          (event.key === "ArrowUp" || event.key === "ArrowLeft" || event.key === "PageUp")
        ) {
          event.preventDefault();
          if (readerOptions.mode === "scroll" && event.key === "ArrowUp") epubScrollStep(-1);
          else void epubStep(false);
        } else if (
          !event.shiftKey &&
          (event.key === "ArrowDown" ||
            event.key === "ArrowRight" ||
            event.key === "PageDown" ||
            event.key === " ")
        ) {
          event.preventDefault();
          if (readerOptions.mode === "scroll" && event.key === "ArrowDown") epubScrollStep(1);
          else void epubStep(true);
        }
      } else if (readerOptions.mode === "paged") {
        if (
          !event.shiftKey &&
          (event.key === "ArrowUp" || event.key === "ArrowLeft" || event.key === "PageUp")
        ) {
          event.preventDefault();
          textStep(-1);
        } else if (
          !event.shiftKey &&
          (event.key === "ArrowDown" ||
            event.key === "ArrowRight" ||
            event.key === "PageDown" ||
            event.key === " ")
        ) {
          event.preventDefault();
          textStep(1);
        }
      } else if (!event.shiftKey && (event.key === "ArrowUp" || event.key === "PageUp")) {
        event.preventDefault();
        scrollReaderBy(-1);
      } else if (
        !event.shiftKey &&
        (event.key === "ArrowDown" || event.key === "PageDown" || event.key === " ")
      ) {
        event.preventDefault();
        scrollReaderBy(1);
      }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "b") {
      event.preventDefault();
      toggleSidebar();
    }
  }

  const collectionTree = $derived(buildCollectionTree(collections));
  const flatCollections = $derived(flattenCollectionTree(collectionTree));
  const visibleCollectionRows = $derived.by(() => {
    const hidden = new Set<string>();
    const rows: FlatCollection[] = [];
    for (const item of flatCollections) {
      if (item.parentId && hidden.has(item.parentId)) {
        hidden.add(item.collection.id);
        continue;
      }
      rows.push(item);
      if (item.hasChildren && !expandedCollections[item.collection.id]) {
        hidden.add(item.collection.id);
      }
    }
    return rows;
  });
  const activeCollection = $derived(
    activeCollectionId
      ? (collections.find((item) => item.id === activeCollectionId) ?? null)
      : null,
  );
  const activeCollectionPath = $derived(
    activeCollection ? collectionPath(collections, activeCollection.id) : [],
  );
  const activeCollectionChildren = $derived(
    activeCollectionId ? collectionChildren(collections, activeCollectionId) : [],
  );
  const collectionCounts = $derived.by(() => {
    const record: Record<string, number> = {};
    for (const item of collections) {
      record[item.id] = collectionBookHashes(collectionBooks, collectionTree, item.id).length;
    }
    return record;
  });
  const activeCollectionHashes = $derived(
    activeCollectionId
      ? new Set(collectionBookHashes(collectionBooks, collectionTree, activeCollectionId))
      : null,
  );
  const scopedBooks = $derived(
    activeCollectionHashes
      ? books.filter((book) => activeCollectionHashes.has(book.hash))
      : books,
  );
  const counts = $derived(formatCounts(scopedBooks));
  const visible = $derived(sortBooks(filterBooks(scopedBooks, query, formatFilter), sortMode));
  const selected = $derived(visible.find((book) => book.hash === selectedHash) ?? null);
  const canSelectHere = $derived(
    !loading &&
      books.length > 0 &&
      (navSection === "library" || (navSection === "collections" && activeCollectionId !== null)),
  );
  const allVisibleSelected = $derived(allSelected(visible, selectedHashes));
  const shareableSelected = $derived(shareableHashes(books, selectedHashes));
  const totalSize = $derived(books.reduce((sum, book) => sum + book.size, 0));
  const scopedSize = $derived(scopedBooks.reduce((sum, book) => sum + book.size, 0));
  const readingProgress = $derived.by(() => {
    const record: Record<string, ReadingProgress> = {};
    for (const hash of Object.keys(progress)) {
      record[hash] = { percent: progress[hash], updatedAt: progressUpdatedAt[hash] ?? 0 };
    }
    return record;
  });
  const inProgress = $derived(sortContinueReading(books, readingProgress));
  const shelfBooks = $derived(inProgress.slice(0, 3));
  const heroBook = $derived(inProgress[0] ?? null);
  const viewTitle = $derived(
    navSection === "continue"
      ? "Continue reading"
      : navSection === "collections"
        ? activeCollection
          ? activeCollection.name
          : "Collections"
        : activeCollection
          ? activeCollection.name
          : formatFilter === "all"
            ? "Library"
            : formatName(formatFilter),
  );
  const viewCount = $derived(
    navSection === "continue"
      ? plural(inProgress.length, "book")
      : navSection === "collections" && !activeCollection
        ? plural(flatCollections.length, "folder")
        : visible.length === scopedBooks.length
          ? `${plural(scopedBooks.length, "book")} · ${formatBytes(scopedSize)}`
          : `${visible.length} of ${plural(scopedBooks.length, "book")}`,
  );
  const phoneReader = $derived(viewportWidth <= 760);
  const currentBookmark = $derived.by(() => {
    if (!reading || readerLoading || bookmarks.length === 0) return null;
    const locator = currentLocator();
    return bookmarks.find((bookmark) => bookmarkMatches(bookmark.locator, locator)) ?? null;
  });

  $effect(() => {
    if (loading) return;
    // Cloud-only rows have no local file, so there is nothing to preview yet.
    if (view === "gallery") {
      for (const book of visible) {
        if (!isCloudOnly(book)) ensurePreview(book.hash, book.format);
      }
      for (const book of shelfBooks) {
        if (!isCloudOnly(book)) ensurePreview(book.hash, book.format);
      }
      if (heroBook && !isCloudOnly(heroBook)) ensurePreview(heroBook.hash, heroBook.format);
    } else if (selected && !isCloudOnly(selected)) {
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

  // Restart the idle timer whenever a layer opens/closes or the mode changes.
  $effect(() => {
    const active = reading !== null;
    const mode = readerOptions.mode;
    const layers = settingsOpen || notesOpen || bookmarksOpen || navigationOpen || searchOpen || editing;
    if (!active) return;
    void mode;
    void layers;
    pokeChrome();
  });

  // A synced delete can remove the active folder; fall back to the whole library.
  $effect(() => {
    if (activeCollectionId && !collections.some((item) => item.id === activeCollectionId)) {
      activeCollectionId = null;
    }
  });

  // Keep the selection in step with the library after syncs and removals.
  $effect(() => {
    if (selectedHashes.length === 0) return;
    const next = pruneHashes(selectedHashes, books);
    if (next.length !== selectedHashes.length) selectedHashes = next;
  });

  // Selection only exists on the library or an open collection folder.
  $effect(() => {
    if (selecting && !canSelectHere) exitSelection();
  });

  // Any sheet, menu or editor opening supersedes the chapter transition page.
  $effect(() => {
    if (!epubTransition) return;
    if (
      settingsOpen ||
      notesOpen ||
      bookmarksOpen ||
      navigationOpen ||
      searchOpen ||
      editing ||
      readerMenu ||
      highlightMenu ||
      pendingSelection
    ) {
      cancelEpubTransition();
    }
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
  oncontextmenu={onContextMenu}
  onpointerdown={onWindowPointerDown}
/>

{#snippet icon(name: IconName, size = 20)}
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >{@html ICONS[name]}</svg>
{/snippet}

{#snippet formatIcon(format: LibraryBook["format"], size = 18)}
  {@render icon(format === "epub" ? "book" : format === "pdf" ? "file" : format === "markdown" ? "markdown" : "text", size)}
{/snippet}

{#snippet coverContent(book: LibraryBook, preview: string | null | undefined, initialSize: string)}
  {#if !isCloudOnly(book) && canHavePreview(book.format) && preview === undefined}
    <span class="skeleton" aria-hidden="true"></span>
  {:else if preview}
    <img src={preview} alt="" loading="lazy" decoding="async" draggable="false" />
  {:else}
    <span class="cover-fallback" data-format={book.format}>
      <span class="cover-fallback-title" style="font-size: {initialSize}">
        {titleFromPath(book.path)}
      </span>
      <span class="cover-fallback-format">{formatFormat(book.format)}</span>
    </span>
  {/if}
{/snippet}

{#snippet downloadBadge(book: LibraryBook)}
  {@const downloading = !!downloadingHashes[book.hash]}
  <button
    class="download-badge"
    class:busy={downloading}
    type="button"
    disabled={downloading}
    aria-label={`Download ${titleFromPath(book.path)} for offline reading`}
    title="Download for offline reading"
    onclick={(event) => {
      event.stopPropagation();
      event.preventDefault();
      void downloadBook(book);
    }}
    onpointerdown={(event) => event.stopPropagation()}
    ondblclick={(event) => event.stopPropagation()}
  >
    {#if downloading}
      <span class="download-spinner" aria-hidden="true"></span>
    {:else}
      {@render icon("download", 16)}
    {/if}
  </button>
{/snippet}

{#snippet themeControl()}
  <div class="theme-seg" role="group" aria-label="Appearance">
    <button
      type="button"
      class:active={themeMode === "auto"}
      aria-pressed={themeMode === "auto"}
      onclick={() => setTheme("auto")}
    >
      {@render icon("auto", 16)} Auto
    </button>
    <button
      type="button"
      class:active={themeMode === "light"}
      aria-pressed={themeMode === "light"}
      onclick={() => setTheme("light")}
    >
      {@render icon("sun", 16)} Light
    </button>
    <button
      type="button"
      class:active={themeMode === "dark"}
      aria-pressed={themeMode === "dark"}
      onclick={() => setTheme("dark")}
    >
      {@render icon("moon", 16)} Dark
    </button>
  </div>
{/snippet}

{#snippet scrubber()}
  <input
    class="scrubber"
    type="range"
    min="0"
    max="1000"
    step="1"
    value={Math.round(scrubValue * 1000)}
    oninput={onScrubInput}
    onchange={commitScrub}
    onpointerup={commitScrub}
    onblur={() => (scrubbing = false)}
    disabled={readerLoading || editing}
    aria-label="Reading position"
    aria-valuetext={formatPercent(scrubValue)}
  />
{/snippet}

{#snippet collectionList()}
  {#if visibleCollectionRows.length === 0}
    <p class="collections-empty">No folders yet. Create one to group books.</p>
  {:else}
    <ul class="collection-tree">
      {#each visibleCollectionRows as row (row.collection.id)}
        {@const collection = row.collection}
        <li
          class="collection-row"
          class:active={activeCollectionId === collection.id}
          style="--depth: {Math.min(row.depth, 4)}"
        >
          {#if row.hasChildren}
            <button
              class="collection-toggle"
              type="button"
              aria-label={expandedCollections[collection.id]
                ? `Collapse ${collection.name}`
                : `Expand ${collection.name}`}
              aria-expanded={!!expandedCollections[collection.id]}
              onclick={() => toggleCollectionExpanded(collection.id)}
            >
              {@render icon(expandedCollections[collection.id] ? "chevronDown" : "chevronRight", 14)}
            </button>
          {:else}
            <span class="collection-toggle" aria-hidden="true"></span>
          {/if}
          <button
            class="collection-select"
            type="button"
            aria-pressed={activeCollectionId === collection.id}
            onclick={() => selectCollection(collection.id)}
          >
            {@render icon("folder", 17)}
            <span class="collection-name">{collection.name}</span>
            <span class="collection-count">{collectionCounts[collection.id] ?? 0}</span>
          </button>
          <button
            class="icon-button subtle collection-more"
            type="button"
            aria-label={`Actions for ${collection.name}`}
            aria-haspopup="menu"
            aria-expanded={collectionMenu?.collection.id === collection.id}
            onclick={(event) => openCollectionMenu(event, collection)}
          >
            {@render icon("dots", 16)}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#snippet collectionsBrowser()}
  <ul class="collections-list">
    {#each visibleCollectionRows as row (row.collection.id)}
      {@const collection = row.collection}
      {@const bookCount = collectionCounts[collection.id] ?? 0}
      {@const childCount = collectionChildren(collections, collection.id).length}
      <li class="collection-card" style="--depth: {Math.min(row.depth, 4)}">
        {#if row.hasChildren}
          <button
            class="collection-toggle"
            type="button"
            aria-label={expandedCollections[collection.id]
              ? `Collapse ${collection.name}`
              : `Expand ${collection.name}`}
            aria-expanded={!!expandedCollections[collection.id]}
            onclick={() => toggleCollectionExpanded(collection.id)}
          >
            {@render icon(expandedCollections[collection.id] ? "chevronDown" : "chevronRight", 14)}
          </button>
        {:else}
          <span class="collection-toggle" aria-hidden="true"></span>
        {/if}
        <button
          class="collection-card-main"
          type="button"
          onclick={() => selectCollection(collection.id)}
        >
          <span class="collection-card-icon">{@render icon("folder", 20)}</span>
          <span class="collection-card-text">
            <span class="collection-card-name">{collection.name}</span>
            <span class="collection-card-meta">
              {plural(bookCount, "book")}{childCount > 0
                ? ` · ${plural(childCount, "subfolder")}`
                : ""}
            </span>
          </span>
        </button>
        <button
          class="icon-button subtle collection-more"
          type="button"
          aria-label={`Actions for ${collection.name}`}
          aria-haspopup="menu"
          aria-expanded={collectionMenu?.collection.id === collection.id}
          onclick={(event) => openCollectionMenu(event, collection)}
        >
          {@render icon("dots", 16)}
        </button>
      </li>
    {/each}
  </ul>
{/snippet}

<div class="stage">
{#if reading}
  <section
    class="reader"
    class:chrome-hidden={chromeHidden && phoneReader}
    aria-label="Reader"
    in:fade={{ duration: prefersReducedMotion.current ? 0 : 200 }}
    out:fade={{ duration: prefersReducedMotion.current ? 0 : 140 }}
  >
    <header class="reader-bar">
      <button class="icon-button reader-back" type="button" onclick={() => closeReader()} aria-label="Back to library" title="Back to library (Esc)">
        {@render icon("arrowLeft")}
      </button>
      <div class="reader-title">
        <span class="reader-name">{titleFromPath(reading.path)}</span>
        <span class="reader-meta">{formatName(reading.format)} · {formatBytes(reading.size)}</span>
      </div>
      {#if !editing && (reading.format === "pdf" || ((reading.format === "epub" || reading.format === "markdown" || reading.format === "txt") && readerOptions.mode === "paged"))}
        <div class="page-controls">
          <button
            class="icon-button"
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
            {@render icon("back")}
          </button>
          {#if reading.format === "pdf"}
            <span class="page-count">{pdfPage}{pdfShownCount() === 2 ? `–${pdfPage + 1}` : ""} / {pdfPages || "…"}</span>
          {:else if reading.format !== "epub"}
            <span class="page-count">{textPage} / {textPages}</span>
          {/if}
          <button
            class="icon-button"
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
            {@render icon("forward")}
          </button>
        </div>
      {/if}
      {#if !editing && reading.format === "pdf"}
        <div class="zoom-controls">
          <button
            class="icon-button"
            type="button"
            onclick={() => pdfStepZoom(-1)}
            disabled={typeof readerOptions.pdfZoom === "number" &&
              readerOptions.pdfZoom <= PDF_ZOOM_MIN}
            aria-label="Zoom out"
            title="Zoom out (Ctrl −)"
          >
            {@render icon("zoomOut")}
          </button>
          <span class="zoom-value" title="PDF zoom">{pdfZoomLabel(readerOptions.pdfZoom)}</span>
          <button
            class="icon-button"
            type="button"
            onclick={() => pdfStepZoom(1)}
            disabled={typeof readerOptions.pdfZoom === "number" &&
              readerOptions.pdfZoom >= PDF_ZOOM_MAX}
            aria-label="Zoom in"
            title="Zoom in (Ctrl +)"
          >
            {@render icon("zoomIn")}
          </button>
        </div>
      {/if}
      {#if !editing}
        <button
          class="icon-button bookmark-toggle"
          class:active={!!currentBookmark}
          type="button"
          onclick={() => void toggleBookmark()}
          disabled={readerLoading || bookmarkBusy}
          aria-pressed={!!currentBookmark}
          aria-label={currentBookmark ? "Remove bookmark here" : "Bookmark this position"}
          title={currentBookmark ? "Remove bookmark at this position" : "Bookmark this position"}
        >
          {@render icon(currentBookmark ? "bookmarkFilled" : "bookmark")}
        </button>
        <button
          class="text-button bookmarks-trigger"
          class:primary={bookmarksOpen}
          type="button"
          onclick={() => {
            bookmarksOpen = !bookmarksOpen;
            if (bookmarksOpen) {
              notesOpen = false;
              closeNavigation(false);
              closeSearch(false);
            }
            pokeChrome();
          }}
          aria-expanded={bookmarksOpen}
          title="Bookmarks"
        >
          {@render icon("bookmark", 18)}
          <span class="bookmarks-trigger-label">Bookmarks</span>
          {#if bookmarks.length}<span class="count-badge">{bookmarks.length}</span>{/if}
        </button>
        <button
          class="text-button navigation-trigger"
          class:primary={navigationOpen}
          type="button"
          onclick={(event) => toggleNavigation(event.currentTarget)}
          disabled={readerLoading}
          aria-expanded={navigationOpen}
          aria-haspopup="dialog"
          title="Contents"
        >
          {@render icon("list", 18)}
          <span class="navigation-trigger-label">Contents</span>
        </button>
        <button
          class="text-button reader-search-trigger"
          class:primary={searchOpen}
          type="button"
          onclick={(event) => toggleSearch(event.currentTarget)}
          disabled={readerLoading}
          aria-expanded={searchOpen}
          aria-haspopup="dialog"
          title="Search in book"
        >
          {@render icon("search", 18)}
          <span class="reader-search-trigger-label">Search</span>
        </button>
      {/if}
      {#if !editing}
        <button
          class="text-button notes-trigger"
          class:primary={notesOpen}
          type="button"
          onclick={() => {
            notesOpen = !notesOpen;
            if (notesOpen) {
              bookmarksOpen = false;
              closeNavigation(false);
              closeSearch(false);
            }
          }}
          aria-expanded={notesOpen}
          title="Highlights and notes"
        >
          {@render icon("note", 18)}
          <span class="notes-trigger-label">Notes</span>
          {#if annotations.length}<span class="count-badge">{annotations.length}</span>{/if}
        </button>
      {/if}
      {#if !editing}
        <button
          class="icon-button"
          class:active={settingsOpen}
          type="button"
          onclick={() => {
            settingsOpen = !settingsOpen;
            if (settingsOpen) {
              closeNavigation(false);
              closeSearch(false);
            }
          }}
          aria-label="Reading options"
          aria-expanded={settingsOpen}
          title="Reading options"
        >
          {@render icon("sliders")}
        </button>
      {/if}
      {#if reading.format === "markdown" && !editing}
        <button class="text-button edit-trigger" type="button" onclick={startEditing} title="Edit Markdown">
          {@render icon("edit", 18)}
          <span class="edit-trigger-label">Edit</span>
        </button>
      {/if}
      {#if editing}
        <button
          class="text-button primary"
          type="button"
          onclick={() => void saveEditing()}
          disabled={saving}
        >
          {saving ? "Saving…" : "Save"}
        </button>
        <button class="text-button" type="button" onclick={cancelEditing} disabled={saving}>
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
          <span class="option-label">Layout</span>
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
              {#if phoneReader}
                <p class="option-hint">Single column on phones — your spread preference is kept for larger screens.</p>
              {:else}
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
              {/if}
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
        <div class="option-row">
          <span class="option-label">Appearance</span>
          {@render themeControl()}
        </div>
      </div>
    {/if}

    <div
      class="reader-stage"
      class:paged-stage={!editing && readerOptions.mode === "paged"}
      role="group"
      aria-label="Reading area"
      onwheel={onStageWheel}
      onpointerdown={onStagePointerDown}
      onpointermove={onStagePointerMove}
      onpointerup={onStagePointerUp}
      onpointercancel={() => {
        cancelReaderPress();
        gesture = null;
        highlightTap = null;
      }}
    >
      {#if reading.format === "epub"}
        <div class="epub-host" bind:this={epubHost}></div>
      {:else}
        <div
          class="reader-scroll"
          class:paged={!editing && readerOptions.mode === "paged"}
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
      {#if epubTransition}
        {@const transition = epubTransition}
        <div
          class="epub-transition"
          role="group"
          aria-label="Chapter transition"
          tabindex="-1"
          bind:this={epubTransitionEl}
          onpointerdown={onTransitionPointerDown}
          onpointerup={onTransitionPointerUp}
          onpointercancel={onTransitionPointerCancel}
        >
          <div class="epub-transition-inner">
            <div class="epub-transition-section">
              <p class="epub-transition-label">Previous:</p>
              <div class="epub-transition-row">
                <span class="epub-transition-check" aria-hidden="true">
                  {@render icon("check", 13)}
                </span>
                <span class="epub-transition-title" title={transition.previous.label}>
                  {transition.previous.label}
                </span>
              </div>
              <p class="epub-transition-source">{transition.previous.source}</p>
            </div>
            <div class="epub-transition-section">
              <p class="epub-transition-label">Current:</p>
              <div class="epub-transition-row">
                <span class="epub-transition-check" aria-hidden="true">
                  {@render icon("check", 13)}
                </span>
                <span class="epub-transition-title" title={transition.current.label}>
                  {transition.current.label}
                </span>
              </div>
              <p class="epub-transition-source">{transition.current.source}</p>
            </div>
          </div>
          <div class="epub-transition-foot">
            <span class="epub-transition-hint">
              {transition.direction === "forward"
                ? "Scroll or tap to continue"
                : "Scroll or tap to go back"}
            </span>
            <span class="epub-transition-count">1 / 1</span>
          </div>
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
              class="icon-button"
              type="button"
              onclick={() => (notesOpen = false)}
              aria-label="Close highlights and notes"
              title="Close"
            >
              {@render icon("close", 18)}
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
      {#if bookmarksOpen}
        <button
          class="notes-scrim"
          type="button"
          aria-label="Close bookmarks"
          onclick={() => (bookmarksOpen = false)}
        ></button>
        <aside class="notes-panel bookmarks-panel" aria-label="Bookmarks">
          <header class="notes-head">
            <div>
              <p class="notes-title">Bookmarks</p>
              <p class="notes-sub">
                {bookmarksLoading
                  ? "Loading…"
                  : bookmarks.length === 0
                    ? "None yet"
                    : `${bookmarks.length} ${bookmarks.length === 1 ? "bookmark" : "bookmarks"}`}
              </p>
            </div>
            <button
              class="icon-button"
              type="button"
              onclick={() => (bookmarksOpen = false)}
              aria-label="Close bookmarks"
              title="Close"
            >
              {@render icon("close", 18)}
            </button>
          </header>
          {#if bookmarkError}
            <p class="notes-error" role="alert">{bookmarkError}</p>
          {/if}
          {#if bookmarksLoading}
            <p class="notes-empty">Loading bookmarks…</p>
          {:else if bookmarks.length === 0}
            <p class="notes-empty">
              No bookmarks yet. Tap the bookmark button while reading to save your place.
            </p>
            {#if bookmarkError && reading}
              <button
                class="text-action bookmark-retry"
                type="button"
                onclick={() => {
                  if (reading) void loadBookmarks(reading.hash);
                }}
              >
                Try again
              </button>
            {/if}
          {:else}
            <ul class="notes-list">
              {#each bookmarks as bookmark (bookmark.id)}
                <li class="bookmark-row">
                  <button
                    class="bookmark-jump"
                    type="button"
                    onclick={() => void jumpToBookmark(bookmark)}
                    title="Go to bookmark"
                  >
                    <span class="bookmark-label">
                      {bookmark.label || bookmarkLabel(bookmark.locator)}
                    </span>
                    <span class="bookmark-meta">
                      {formatPercent(bookmarkPercent(bookmark.locator))} · {formatAdded(bookmark.createdAt)}
                    </span>
                  </button>
                  <button
                    class="icon-button subtle bookmark-delete"
                    type="button"
                    onclick={() => void removeBookmark(bookmark)}
                    disabled={bookmarkBusy}
                    aria-label={`Delete bookmark ${bookmark.label || bookmarkLabel(bookmark.locator)}`}
                    title="Delete bookmark"
                  >
                    {@render icon("trash", 16)}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </aside>
      {/if}
      {#if navigationOpen}
        <button
          class="notes-scrim"
          type="button"
          aria-label="Close contents"
          onclick={() => closeNavigation()}
        ></button>
        <aside class="notes-panel navigation-panel" aria-label="Contents">
          <header class="notes-head">
            <div>
              <p class="notes-title">Contents</p>
              <p class="notes-sub">{navigationSubtitle}</p>
            </div>
            <button
              class="icon-button"
              type="button"
              bind:this={navigationCloseEl}
              onclick={() => closeNavigation()}
              aria-label="Close contents"
              title="Close"
            >
              {@render icon("close", 18)}
            </button>
          </header>
          <div class="nav-jump">
            {#if pageJumpAvailable}
              <form
                class="nav-jump-form"
                onsubmit={(event) => {
                  event.preventDefault();
                  submitPageJump();
                }}
              >
                <label class="nav-jump-label" for="nav-page-input">Page</label>
                <input
                  id="nav-page-input"
                  class="nav-jump-input"
                  type="text"
                  inputmode="numeric"
                  autocomplete="off"
                  placeholder={`1–${pageJumpMax}`}
                  bind:value={navPageInput}
                />
                <button
                  class="nav-jump-go"
                  type="submit"
                  disabled={navigationBusy || navPageInput.trim() === ""}
                >
                  Go
                </button>
              </form>
            {/if}
            <form
              class="nav-jump-form"
              onsubmit={(event) => {
                event.preventDefault();
                submitPercentJump();
              }}
            >
              <label class="nav-jump-label" for="nav-percent-input">Percent</label>
              <input
                id="nav-percent-input"
                class="nav-jump-input"
                type="text"
                inputmode="numeric"
                autocomplete="off"
                placeholder="0–100"
                bind:value={navPercentInput}
              />
              <button
                class="nav-jump-go"
                type="submit"
                disabled={navigationBusy || navPercentInput.trim() === ""}
              >
                Go
              </button>
            </form>
          </div>
          {#if navigationError}
            <p class="notes-error" role="alert">{navigationError}</p>
          {/if}
          {#if navigationLoading}
            <p class="nav-loading" role="status">
              <span class="nav-spinner" aria-hidden="true"></span>
              Loading contents…
            </p>
          {:else if reading.format === "txt"}
            <p class="notes-empty">
              No table of contents for plain text. Use the jump controls above to move through the
              book.
            </p>
          {:else if navigationRows.length === 0}
            <p class="notes-empty">
              {#if reading.format === "epub"}
                This book has no table of contents. Use the percent jump above to move through it.
              {:else if reading.format === "pdf"}
                {navigationError
                  ? "The outline could not be loaded. Use the jump controls above to go to a page or percent."
                  : "This PDF has no outline. Use the jump controls above to go to a page or percent."}
              {:else}
                No headings found in this Markdown file. Use the jump controls above to move
                through the document.
              {/if}
            </p>
          {:else}
            <ul class="notes-list nav-list">
              {#each visibleNavigationRows as row (row.key)}
                {@const active =
                  reading.format === "epub" &&
                  row.kind === "epub" &&
                  row.epubId !== null &&
                  row.epubId === activeEpubTocId}
                {@const target = isNavigationTarget(row)}
                <li
                  class="nav-row"
                  class:active
                  style="--nav-depth: {Math.min(row.depth, 6)}"
                >
                  {#if row.hasChildren}
                    <button
                      class="nav-toggle"
                      type="button"
                      onclick={() => toggleNavigationExpanded(row.key)}
                      aria-expanded={!!expandedNavigationIds[row.key]}
                      aria-label={`${expandedNavigationIds[row.key] ? "Collapse" : "Expand"} ${row.label}`}
                      title={expandedNavigationIds[row.key] ? "Collapse" : "Expand"}
                    >
                      {@render icon(expandedNavigationIds[row.key] ? "chevronDown" : "chevronRight", 16)}
                    </button>
                  {:else}
                    <span class="nav-toggle-spacer" aria-hidden="true"></span>
                  {/if}
                  {#if target}
                    <button
                      class="nav-item-button"
                      class:active
                      type="button"
                      onclick={() => onNavigationRow(row)}
                      aria-current={active ? "location" : undefined}
                      title={row.label}
                    >
                      {row.label}
                    </button>
                  {:else if row.hasChildren}
                    <button
                      class="nav-item-button group-label"
                      type="button"
                      onclick={() => toggleNavigationExpanded(row.key)}
                      aria-expanded={!!expandedNavigationIds[row.key]}
                    >
                      {row.label}
                    </button>
                  {:else}
                    <span class="nav-item-button disabled" aria-disabled="true">{row.label}</span>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </aside>
      {/if}
      {#if searchOpen}
        <button
          class="notes-scrim"
          type="button"
          aria-label="Close search"
          onclick={() => closeSearch()}
        ></button>
        <aside class="notes-panel reader-search-panel" aria-label="Search in book">
          <header class="notes-head">
            <div>
              <p class="notes-title">Search</p>
              <p class="notes-sub">{searchSubtitle}</p>
            </div>
            <button
              class="icon-button"
              type="button"
              bind:this={searchCloseEl}
              onclick={() => closeSearch()}
              aria-label="Close search"
              title="Close"
            >
              {@render icon("close", 18)}
            </button>
          </header>
          <form
            class="reader-search-form"
            role="search"
            onsubmit={(event) => {
              event.preventDefault();
              submitSearch();
            }}
          >
            <span class="reader-search-icon" aria-hidden="true">{@render icon("search", 16)}</span>
            <input
              class="reader-search-input"
              type="search"
              placeholder="Search in book"
              aria-label="Search in book"
              autocomplete="off"
              spellcheck="false"
              enterkeyhint="search"
              bind:this={searchInputEl}
              value={searchQuery}
              oninput={onSearchInput}
              onkeydown={onSearchInputKeydown}
            />
            {#if searchQuery}
              <button
                class="icon-button subtle reader-search-clear"
                type="button"
                onclick={clearSearchInput}
                aria-label="Clear search"
                title="Clear search"
              >
                {@render icon("close", 16)}
              </button>
            {/if}
          </form>
          {#if searchError}
            <p class="notes-error" role="alert">{searchError}</p>
          {/if}
          {#if searchPhase === "running"}
            <div class="reader-search-status" role="status">
              <span class="nav-spinner" aria-hidden="true"></span>
              <span class="reader-search-status-text">{searchProgressLabel}</span>
              <button class="text-action reader-search-cancel" type="button" onclick={cancelSearch}>
                Cancel
              </button>
            </div>
          {:else if searchCancelled}
            <p class="reader-search-note" role="status">
              {searchResults.length === 0
                ? "Search cancelled before any matches were found."
                : "Search cancelled — showing matches found so far."}
            </p>
          {:else if searchTruncated}
            <p class="reader-search-note" role="status">
              Showing the first {SEARCH_RESULT_CAP} matches. Refine the search to see fewer.
            </p>
          {/if}
          {#if searchResults.length > 0}
            <ul class="notes-list reader-search-list" bind:this={searchListEl}>
              {#each searchResults as result, index (result.id)}
                <li class="reader-search-row">
                  <button
                    class="reader-search-result"
                    class:selected={index === searchSelectedIndex}
                    type="button"
                    data-search-index={index}
                    aria-current={index === searchSelectedIndex ? "true" : undefined}
                    onclick={() => void jumpToSearchResult(result)}
                  >
                    {#if result.label}
                      <span class="reader-search-label">{result.label}</span>
                    {/if}
                    <span class="reader-search-excerpt"><span>{result.excerpt.pre}</span><mark>{result.excerpt.match}</mark><span>{result.excerpt.post}</span></span>
                  </button>
                </li>
              {/each}
            </ul>
          {:else if searchPhase === "done" && !searchCancelled && !searchTruncated && !searchError}
            <p class="notes-empty">No matches for “{searchCommittedQuery}”.</p>
          {:else if searchPhase === "idle" && normalizeSearchQuery(searchQuery).length >= 1}
            <p class="notes-empty">Type at least one more character to search.</p>
          {:else if searchPhase === "idle"}
            <p class="notes-empty">
              Find words or phrases in this book. Results appear as you type.
            </p>
          {/if}
        </aside>
      {/if}
    </div>

    <div class="reader-dock">
      <button
        class="icon-button"
        type="button"
        onclick={() => stepReader(-1)}
        disabled={reading.format === "pdf" ? pdfPage <= 1 : reading.format === "epub" ? readerLoading : readerLoading || textPage <= 1}
        aria-label="Previous page"
      >
        {@render icon("back")}
      </button>
      <div class="dock-track">
        {@render scrubber()}
        <span class="dock-count">{pageCounter}</span>
      </div>
      <button
        class="icon-button"
        type="button"
        onclick={() => stepReader(1)}
        disabled={reading.format === "pdf" ? pdfAtEnd() : reading.format === "epub" ? readerLoading : readerLoading || textPage >= textPages}
        aria-label="Next page"
      >
        {@render icon("forward")}
      </button>
      <button
        class="icon-button dock-bookmarks"
        class:active={bookmarksOpen}
        type="button"
        onclick={() => {
          bookmarksOpen = !bookmarksOpen;
          if (bookmarksOpen) {
            notesOpen = false;
            closeNavigation(false);
            closeSearch(false);
          }
          pokeChrome();
        }}
        aria-label="Bookmarks"
        aria-expanded={bookmarksOpen}
        title="Bookmarks"
      >
        {@render icon("bookmark")}
        {#if bookmarks.length}<span class="count-badge">{bookmarks.length}</span>{/if}
      </button>
      <button
        class="icon-button dock-navigation"
        class:active={navigationOpen}
        type="button"
        onclick={(event) => toggleNavigation(event.currentTarget)}
        disabled={readerLoading}
        aria-label="Contents"
        aria-expanded={navigationOpen}
        aria-haspopup="dialog"
        title="Contents"
      >
        {@render icon("list")}
      </button>
      <button
        class="icon-button dock-search"
        class:active={searchOpen}
        type="button"
        onclick={(event) => toggleSearch(event.currentTarget)}
        disabled={readerLoading}
        aria-label="Search in book"
        aria-expanded={searchOpen}
        aria-haspopup="dialog"
        title="Search in book"
      >
        {@render icon("search")}
      </button>
    </div>
    <div class="reader-progress">
      <span style="width: {(scrubValue * 100).toFixed(1)}%"></span>
      <div class="progress-scrub">{@render scrubber()}</div>
    </div>
    {#if pendingSelection && !editing && !readerMenu}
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
    {#if readerMenu}
      {@const rmenu = readerMenu}
      <div
        class="book-menu reader-menu"
        class:touch={rmenu.touch}
        role="menu"
        aria-label={rmenu.hasSelection ? "Selection actions" : "Reader actions"}
        tabindex="-1"
        bind:this={readerMenuEl}
        style={rmenu.touch ? undefined : `left: ${rmenu.x}px; top: ${rmenu.y}px`}
        onkeydown={onReaderMenuKeydown}
      >
        {#if rmenu.hasSelection}
          <button
            class="book-menu-item"
            role="menuitem"
            type="button"
            onclick={() => onReaderMenuHighlight(false)}
            disabled={savingAnnotation}
          >
            {@render icon("edit", 16)}
            <span>Highlight</span>
          </button>
          <button
            class="book-menu-item"
            role="menuitem"
            type="button"
            onclick={() => onReaderMenuHighlight(true)}
            disabled={savingAnnotation}
          >
            {@render icon("note", 16)}
            <span>Highlight + note</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={() => void onReaderMenuCopy()}>
            {@render icon("copy", 16)}
            <span>Copy</span>
          </button>
          <div class="menu-sep" role="separator"></div>
          <button
            class="book-menu-item"
            role="menuitem"
            type="button"
            onclick={onReaderMenuToggleBookmark}
            disabled={readerLoading || bookmarkBusy}
          >
            {@render icon(currentBookmark ? "bookmarkFilled" : "bookmark", 16)}
            <span>{currentBookmark ? "Remove bookmark" : "Add bookmark"}</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuOpenBookmarks}>
            {@render icon("bookmark", 16)}
            <span>Bookmarks</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuSearch}>
            {@render icon("search", 16)}
            <span>Search in book</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuBack}>
            {@render icon("arrowLeft", 16)}
            <span>Back to library</span>
          </button>
        {:else}
          <button
            class="book-menu-item"
            role="menuitem"
            type="button"
            onclick={onReaderMenuToggleBookmark}
            disabled={readerLoading || bookmarkBusy}
          >
            {@render icon(currentBookmark ? "bookmarkFilled" : "bookmark", 16)}
            <span>{currentBookmark ? "Remove bookmark" : "Add bookmark"}</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuOpenBookmarks}>
            {@render icon("bookmark", 16)}
            <span>Bookmarks</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuSearch}>
            {@render icon("search", 16)}
            <span>Search in book</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuOpenNotes}>
            {@render icon("note", 16)}
            <span>Notes</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuOpenSettings}>
            {@render icon("sliders", 16)}
            <span>Reading settings</span>
          </button>
          <div class="menu-sep" role="separator"></div>
          <button class="book-menu-item danger" role="menuitem" type="button" onclick={onReaderMenuRemove}>
            {@render icon("trash", 16)}
            <span>Remove from library…</span>
          </button>
          <button class="book-menu-item" role="menuitem" type="button" onclick={onReaderMenuBack}>
            {@render icon("arrowLeft", 16)}
            <span>Back to library</span>
          </button>
        {/if}
      </div>
    {/if}
    {#if highlightMenu}
      {@const highlight = highlightMenu.annotation}
      <div
        class="highlight-menu"
        class:touch={highlightMenu.touch}
        role="menu"
        aria-label="Highlight actions"
        tabindex="-1"
        bind:this={highlightMenuEl}
        style={highlightMenu.touch ? undefined : `left: ${highlightMenu.x}px; top: ${highlightMenu.y}px`}
        onkeydown={onHighlightMenuKeydown}
      >
        <p class="highlight-quote">{highlight.quote}</p>
        {#if highlight.note.trim()}
          <p class="highlight-note">{highlight.note}</p>
        {/if}
        <button
          class="book-menu-item danger"
          role="menuitem"
          type="button"
          onclick={removeHighlightFromMenu}
        >
          {@render icon("trash", 16)}
          <span>Remove highlight</span>
        </button>
        <button
          class="book-menu-item"
          role="menuitem"
          type="button"
          onclick={openNotesFromHighlight}
        >
          {@render icon("note", 16)}
          <span>Open notes</span>
        </button>
      </div>
    {/if}
    {#if bookmarkError && !bookmarksOpen}
      <p class="reader-toast" role="alert">{bookmarkError}</p>
    {:else if readerNotice}
      <p class="reader-toast" role="status">{readerNotice}</p>
    {/if}
  </section>
{:else}

<div
  class="shell"
  class:sidebar-collapsed={sidebarCollapsed}
  in:fade={{ duration: prefersReducedMotion.current ? 0 : 200 }}
  out:fade={{ duration: prefersReducedMotion.current ? 0 : 140 }}
>
  <aside class="sidebar" class:collapsed={sidebarCollapsed} aria-label="Library navigation">
    <div class="sidebar-expanded" aria-hidden={sidebarCollapsed} inert={sidebarCollapsed}>
      <div class="brand">
        <div class="brand-text">
          <span class="brand-mark">{@render icon("glasses", 24)}</span>
          <span class="wordmark">Spectacles</span>
        </div>
        <button
          class="icon-button subtle brand-toggle"
          type="button"
          onclick={toggleSidebar}
          aria-label="Collapse sidebar"
          aria-expanded={!sidebarCollapsed}
          title="Collapse sidebar (Ctrl+B)"
        >
          {@render icon("sidebar", 18)}
        </button>
      </div>

      <nav class="side-nav" aria-label="Sections">
        <button
          class="nav-item"
          class:active={navSection === "library"}
          type="button"
          aria-pressed={navSection === "library"}
          onclick={openLibrary}
        >
          {@render icon("home", 18)}
          <span>Library</span>
          <span class="nav-count">{books.length}</span>
        </button>
        <button
          class="nav-item"
          class:active={navSection === "continue"}
          type="button"
          aria-pressed={navSection === "continue"}
          onclick={openContinue}
        >
          {@render icon("clock", 18)}
          <span>Continue</span>
          <span class="nav-count">{inProgress.length}</span>
        </button>
        <button
          class="nav-item"
          class:active={navSection === "collections"}
          type="button"
          aria-pressed={navSection === "collections"}
          onclick={openCollections}
        >
          {@render icon("folder", 18)}
          <span>Collections</span>
          <span class="nav-count">{collections.length}</span>
        </button>
        <button class="nav-item" type="button" onclick={() => void openSync()}>
          {@render icon("sync", 18)}
          <span>Sync</span>
          {#if syncInfo?.configured}<span class="sync-dot" class:on={true} aria-hidden="true"></span>{/if}
        </button>
        <button class="nav-item" type="button" onclick={() => (settingsSheetOpen = true)}>
          {@render icon("sliders", 18)}
          <span>Settings</span>
        </button>
      </nav>

      {#if navSection === "library" || navSection === "collections"}
        <nav class="side-nav collections" aria-label="Collections">
          <div class="nav-head">
            <p class="nav-label">Collections</p>
            <button
              class="icon-button subtle collection-add"
              type="button"
              onclick={() => openCollectionDialog({ mode: "create", parentId: null })}
              aria-label="New folder"
              title="New folder"
            >
              {@render icon("plus", 16)}
            </button>
          </div>
          {@render collectionList()}
        </nav>
      {/if}

      {#if books.length > 0 && navSection === "library"}
        <nav class="side-nav formats" aria-label="Format filters">
          <p class="nav-label">Formats</p>
          <button
            class="nav-item"
            class:active={formatFilter === "all"}
            type="button"
            aria-pressed={formatFilter === "all"}
            onclick={() => (formatFilter = "all")}
          >
            {@render icon("grid", 18)}
            <span>All books</span>
            <span class="nav-count">{scopedBooks.length}</span>
          </button>
          {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
            <button
              class="nav-item"
              class:active={formatFilter === format}
              type="button"
              aria-pressed={formatFilter === format}
              onclick={() => (formatFilter = format)}
            >
              {@render formatIcon(format)}
              <span>{formatName(format)}</span>
              <span class="nav-count">{counts[format]}</span>
            </button>
          {/each}
        </nav>
      {/if}

      <div class="sidebar-foot">
        {@render themeControl()}
      </div>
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
        {@render icon("glasses", 22)}
      </button>
      <nav class="rail-nav" aria-label="Sections">
        <button
          class="rail-item"
          class:active={navSection === "library"}
          type="button"
          aria-label="Library ({books.length})"
          aria-pressed={navSection === "library"}
          title="Library"
          onclick={openLibrary}
        >
          {@render icon("home", 18)}
        </button>
        <button
          class="rail-item"
          class:active={navSection === "continue"}
          type="button"
          aria-label="Continue reading ({inProgress.length})"
          aria-pressed={navSection === "continue"}
          title="Continue reading"
          onclick={openContinue}
        >
          {@render icon("clock", 18)}
        </button>
        <button
          class="rail-item"
          class:active={navSection === "collections"}
          type="button"
          aria-label="Collections"
          aria-pressed={navSection === "collections"}
          title="Collections"
          onclick={openCollections}
        >
          {@render icon("folder", 18)}
        </button>
        <button
          class="rail-item"
          type="button"
          aria-label="Sync"
          title="Sync"
          onclick={() => void openSync()}
        >
          {@render icon("sync", 18)}
        </button>
        <button
          class="rail-item"
          type="button"
          aria-label="Settings"
          title="Settings"
          onclick={() => (settingsSheetOpen = true)}
        >
          {@render icon("sliders", 18)}
        </button>
      </nav>
    </div>
  </aside>

  <section class="main">
    <header class="topbar">
      <div class="topbar-left">
        <h1 class="view-title">{viewTitle}</h1>
        {#if !loading}<span class="view-count">{viewCount}</span>{/if}
      </div>

      <div class="controls">
        {#if navSection !== "collections" || activeCollectionId !== null}
        <label class="search" class:open={mobileSearchOpen}>
          {@render icon("search", 16)}
          <span class="sr-only">Search books</span>
          <input
            type="search"
            placeholder="Search titles"
            bind:value={query}
            bind:this={searchEl}
            onkeydown={(event) => {
              if (event.key === "Escape") {
                mobileSearchOpen = false;
                event.currentTarget.blur();
              }
            }}
          />
        </label>
        <button
          class="icon-button search-toggle"
            type="button"
            aria-label="Search books"
            aria-expanded={mobileSearchOpen}
            onclick={() => {
              mobileSearchOpen = !mobileSearchOpen;
              if (mobileSearchOpen) void tick().then(() => searchEl?.focus());
            }}
          >
            {@render icon("search")}
          </button>
        {/if}

        {#if navSection === "library"}
          <button
            class="icon-button collections-toggle"
            type="button"
            aria-label="Collections"
            title="Collections"
            onclick={openCollections}
          >
            {@render icon("folder", 18)}
          </button>
        {/if}

        {#if navSection === "library" || (navSection === "collections" && activeCollectionId !== null)}
          <label class="sort">
            {@render icon("sort", 15)}
            <span class="sr-only">Sort books</span>
            <select bind:value={sortMode}>
              <option value="newest">Newest</option>
              <option value="title">Title A–Z</option>
              <option value="size">Largest</option>
            </select>
          </label>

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
              {@render icon("grid", 16)}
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
              {@render icon("list", 16)}
            </button>
          </div>
        {/if}

        {#if canSelectHere && !selecting && visible.length > 0}
          <button
            class="icon-button select-toggle"
            type="button"
            aria-label="Select books"
            title="Select"
            onclick={() => enterSelection()}
          >
            {@render icon("select", 18)}
          </button>
        {/if}

        {#if navSection === "collections" && !activeCollectionId}
          <button
            class="button primary new-folder-button"
            type="button"
            onclick={() => openCollectionDialog({ mode: "create", parentId: null })}
          >
            {@render icon("folderPlus", 16)}
            New folder
          </button>
        {/if}

        <button
          class="icon-button sync-status"
          class:on={syncInfo?.configured}
          type="button"
          onclick={() => void openSync()}
          aria-label="Sync"
          title="Sync progress, highlights and notes"
        >
          {@render icon("sync", 18)}
          {#if syncInfo?.pending}<span class="count-badge">{syncInfo.pending}</span>{/if}
        </button>

        {#if navSection !== "collections" && !loading && books.length > 0}
          <button class="button primary import-button" type="button" onclick={importFiles} disabled={importing}>
            {@render icon("plus", 16)}
            {importing ? "Importing…" : "Import"}
          </button>
        {/if}
      </div>
    </header>

    {#if navSection === "library" && books.length > 0}
      <div class="filter-row" role="group" aria-label="Format filters">
        <button
          class="chip"
          class:active={formatFilter === "all"}
          type="button"
          aria-pressed={formatFilter === "all"}
          onclick={() => (formatFilter = "all")}
        >
          All<span class="chip-count">{scopedBooks.length}</span>
        </button>
        {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
          <button
            class="chip"
            class:active={formatFilter === format}
            type="button"
            aria-pressed={formatFilter === format}
            onclick={() => (formatFilter = format)}
          >
            {formatName(format)}<span class="chip-count">{counts[format]}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if navSection === "collections" && activeCollection}
      <section class="folder-view" aria-label="Folder view">
        <nav class="folder-crumbs" aria-label="Folder path">
          <button class="folder-crumb" type="button" onclick={() => selectCollection(null)}>
            {@render icon("folder", 14)}
            <span>Collections</span>
          </button>
          {#each activeCollectionPath as item, index (item.id)}
            <span class="folder-sep" aria-hidden="true">/</span>
            {#if index === activeCollectionPath.length - 1}
              <span class="folder-crumb current" aria-current="page">{item.name}</span>
            {:else}
              <button class="folder-crumb" type="button" onclick={() => selectCollection(item.id)}>
                {item.name}
              </button>
            {/if}
          {/each}
        </nav>
        <div class="folder-head">
          <div class="folder-head-text">
            <h2 class="folder-title">
              {@render icon("folder", 18)}
              <span>{activeCollection.name}</span>
            </h2>
            <p class="folder-sub">
              {plural(scopedBooks.length, "book")} in this folder and its subfolders
            </p>
          </div>
          <div class="folder-actions">
            <button
              class="button ghost"
              type="button"
              onclick={() =>
                openCollectionDialog({ mode: "create", parentId: activeCollectionId })}
            >
              {@render icon("folderPlus", 15)}
              New subfolder
            </button>
            <button
              class="icon-button subtle"
              type="button"
              aria-label={`Rename ${activeCollection.name}`}
              title="Rename folder"
              onclick={() =>
                openCollectionDialog({
                  mode: "rename",
                  id: activeCollection.id,
                  parentId: activeCollection.parentId,
                  name: activeCollection.name,
                })}
            >
              {@render icon("edit", 16)}
            </button>
            <button
              class="icon-button subtle"
              type="button"
              aria-label={`Delete ${activeCollection.name}`}
              title="Delete folder"
              onclick={() => (deleteCollectionTarget = activeCollection)}
            >
              {@render icon("trash", 16)}
            </button>
            <button class="text-button" type="button" onclick={() => selectCollection(null)}>
              ← Collections
            </button>
          </div>
        </div>
        {#if activeCollectionChildren.length > 0}
          <ul class="folder-children" aria-label="Subfolders">
            {#each activeCollectionChildren as child (child.id)}
              <li>
                <button class="folder-chip" type="button" onclick={() => selectCollection(child.id)}>
                  {@render icon("folder", 15)}
                  <span class="folder-chip-name">{child.name}</span>
                  <span class="folder-chip-count">{collectionCounts[child.id] ?? 0}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}

    <div class="workspace">
      {#if importing}
        <div class="progress" aria-hidden="true"><span></span></div>
      {/if}

      {#if loading}
        <div class="gallery-pane" aria-busy="true">
          <p class="sr-only">Opening your library…</p>
          <ul class="gallery" aria-hidden="true">
            {#each Array(10) as _, index (index)}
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
      {:else if navSection === "collections" && !activeCollectionId}
        <div class="collections-page" in:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
          {#if collections.length === 0}
            <div class="collections-blank">
              <span class="collections-blank-icon" aria-hidden="true">{@render icon("folder", 30)}</span>
              <h2>No collections yet</h2>
              <p class="lede">
                Folders group books without moving the files on your device. Make one, then add
                books from any book’s menu.
              </p>
              <button
                class="button primary large"
                type="button"
                onclick={() => openCollectionDialog({ mode: "create", parentId: null })}
              >
                {@render icon("folderPlus", 18)}
                New folder
              </button>
            </div>
          {:else}
            <p class="collections-hint">Folders group books without moving the files on your device.</p>
            {@render collectionsBrowser()}
          {/if}
        </div>
      {:else if books.length === 0 && navSection !== "collections"}
        <div
          class="empty"
          in:fade={{ duration: prefersReducedMotion.current ? 0 : 220 }}
        >
          <div class="empty-art" aria-hidden="true">
            <span class="empty-book b1"></span>
            <span class="empty-book b2"></span>
            <span class="empty-book b3"></span>
          </div>
          <h2>Your library starts here</h2>
          <p class="lede">
            Add EPUB, PDF, Markdown or text files. Everything stays on this device —
            no account needed, sync is optional.
          </p>
          <button class="button primary large" type="button" onclick={importFiles} disabled={importing}>
            {@render icon("plus", 18)}
            {importing ? "Importing…" : "Import books"}
          </button>
        </div>
      {:else if navSection === "continue"}
        <div class="gallery-pane" in:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}>
          {#if inProgress.length === 0}
            <div class="no-matches">
              <p>Nothing in progress yet. Open a book and it will show up here.</p>
              <button class="text-action" type="button" onclick={openLibrary}>
                Browse library
              </button>
            </div>
          {:else}
            <ul class="gallery">
              {#each inProgress as book, index (book.hash)}
                {@const preview = previews[book.hash]}
                {@const readProgress = progress[book.hash] ?? 0}
                <li
                  in:fly={{
                    y: prefersReducedMotion.current ? 0 : 10,
                    duration: prefersReducedMotion.current ? 0 : 180,
                    delay: prefersReducedMotion.current ? 0 : Math.min(index, 10) * 14,
                  }}
                  animate:flip={{ duration: prefersReducedMotion.current ? 0 : 180 }}
                >
                  <button
                    class="tile"
                    type="button"
                    title={book.path}
                    onclick={() => onBookTap(book)}
                    ondblclick={() => onBookOpen(book)}
                    oncontextmenu={(event) => onBookContextMenu(event, book)}
                    onpointerdown={(event) => startBookPress(event, book)}
                    onpointermove={moveBookPress}
                    onpointerup={endBookPress}
                    onpointercancel={cancelBookPress}
                  >
                    <span class="tile-cover">
                      {@render coverContent(book, preview, "15px")}
                      {#if readProgress > 0.005}
                        <span
                          class="tile-progress"
                          style="width: {(Math.min(1, readProgress) * 100).toFixed(1)}%"
                        ></span>
                      {/if}
                    </span>
                    <span class="tile-title">{titleFromPath(book.path)}</span>
                    <span class="tile-meta">{formatPercent(readProgress)} read</span>
                  </button>
                  {#if isCloudOnly(book)}
                    {@render downloadBadge(book)}
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {:else}
        {#if view === "gallery"}
          <div
            class="gallery-pane"
            in:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}
          >
            {#if heroBook && !activeCollectionId && !selecting}
              {@const heroPreview = previews[heroBook.hash]}
              {@const heroPercent = progress[heroBook.hash] ?? 0}
              <section class="continue-hero" aria-label="Continue reading">
                <div class="hero-cover-wrap">
                  <button class="hero-cover" type="button" onclick={() => void openBook(heroBook)} aria-label="Resume {titleFromPath(heroBook.path)}">
                    {@render coverContent(heroBook, heroPreview, "13px")}
                  </button>
                  {#if isCloudOnly(heroBook)}
                    {@render downloadBadge(heroBook)}
                  {/if}
                </div>
                <div class="hero-info">
                  <p class="hero-eyebrow">Continue reading</p>
                  <h2 class="hero-title">{titleFromPath(heroBook.path)}</h2>
                  <p class="hero-meta">{formatName(heroBook.format)} · {formatPercent(heroPercent)} read</p>
                  <div class="hero-progress" aria-hidden="true">
                    <span style="width: {(Math.min(1, heroPercent) * 100).toFixed(1)}%"></span>
                  </div>
                  <button class="button primary" type="button" onclick={() => void openBook(heroBook)}>
                    {@render icon("play", 16)} Resume
                  </button>
                </div>
                {#if shelfBooks.length > 1}
                  <div class="hero-queue">
                    {#each shelfBooks.slice(1) as book (book.hash)}
                      {@const queuePreview = previews[book.hash]}
                      <div class="queue-wrap">
                        <button
                          class="queue-card"
                          class:has-download={isCloudOnly(book)}
                          type="button"
                          onclick={() => void openBook(book)}
                        >
                          <span class="queue-cover">
                            {@render coverContent(book, queuePreview, "10px")}
                          </span>
                          <span class="queue-info">
                            <span class="queue-title">{titleFromPath(book.path)}</span>
                            <span class="queue-meta">{formatPercent(progress[book.hash] ?? 0)}</span>
                          </span>
                        </button>
                        {#if isCloudOnly(book)}
                          {@render downloadBadge(book)}
                        {/if}
                      </div>
                    {/each}
                  </div>
                {/if}
              </section>
            {/if}
            {#if visible.length === 0}
              {#if activeCollection && scopedBooks.length === 0}
                <div class="no-matches collection-empty">
                  <p>
                    No books in this folder yet — open a book’s menu (⋯) or its details in the
                    Library and choose “Add to collection”.
                  </p>
                  <button class="text-action" type="button" onclick={() => selectCollection(null)}>
                    Back to collections
                  </button>
                </div>
              {:else}
                <div class="no-matches">
                  <p>No books match{query.trim() ? ` “${query.trim()}”` : ""}.</p>
                  <button class="text-action" type="button" onclick={clearFilters}>Clear filters</button>
                </div>
              {/if}
            {:else}
              <ul class="gallery">
                {#each visible as book, index (book.hash)}
                  {@const preview = previews[book.hash]}
                  {@const readProgress = progress[book.hash] ?? 0}
                  {@const isPicked = selecting
                    ? selectedHashes.includes(book.hash)
                    : selectedHash === book.hash}
                  <li
                    in:fly={{
                      y: prefersReducedMotion.current ? 0 : 10,
                      duration: prefersReducedMotion.current ? 0 : 180,
                      delay: prefersReducedMotion.current ? 0 : Math.min(index, 10) * 14,
                    }}
                    animate:flip={{ duration: prefersReducedMotion.current ? 0 : 180 }}
                  >
                    <button
                      class="tile"
                      class:selecting={selecting}
                      class:selected={isPicked}
                      type="button"
                      aria-pressed={isPicked}
                      title={book.path}
                      onclick={() => onBookTap(book)}
                      ondblclick={() => onBookOpen(book)}
                      oncontextmenu={(event) => onBookContextMenu(event, book)}
                      onpointerdown={(event) => startBookPress(event, book)}
                      onpointermove={moveBookPress}
                      onpointerup={endBookPress}
                      onpointercancel={cancelBookPress}
                    >
                      <span class="tile-cover">
                        {@render coverContent(book, preview, "15px")}
                        {#if selecting}
                          <span class="select-check" class:checked={isPicked} aria-hidden="true">
                            {#if isPicked}{@render icon("check", 14)}{/if}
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
                    {#if isCloudOnly(book)}
                      {@render downloadBadge(book)}
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {:else}
          <div
            class="list-pane"
            in:fade={{ duration: prefersReducedMotion.current ? 0 : 150 }}
          >
            <div class="columns" aria-hidden="true">
              <span>Title</span>
              <span>Format</span>
              <span>Size</span>
              <span>Added</span>
            </div>

            {#if visible.length === 0}
              {#if activeCollection && scopedBooks.length === 0}
                <div class="no-matches collection-empty">
                  <p>
                    No books in this folder yet — open a book’s menu (⋯) or its details in the
                    Library and choose “Add to collection”.
                  </p>
                  <button class="text-action" type="button" onclick={() => selectCollection(null)}>
                    Back to collections
                  </button>
                </div>
              {:else}
                <div class="no-matches">
                  <p>No books match{query.trim() ? ` “${query.trim()}”` : ""}.</p>
                  <button class="text-action" type="button" onclick={clearFilters}>Clear filters</button>
                </div>
              {/if}
            {:else}
              <ul class="rows">
                {#each visible as book, index (book.hash)}
                  {@const isPicked = selecting
                    ? selectedHashes.includes(book.hash)
                    : selectedHash === book.hash}
                  <li
                    in:fly={{
                      y: prefersReducedMotion.current ? 0 : 5,
                      duration: prefersReducedMotion.current ? 0 : 160,
                      delay: prefersReducedMotion.current ? 0 : Math.min(index, 6) * 12,
                    }}
                    animate:flip={{ duration: prefersReducedMotion.current ? 0 : 160 }}
                  >
                    <button
                      class="row"
                      class:selecting={selecting}
                      class:selected={isPicked}
                      class:has-download={isCloudOnly(book)}
                      type="button"
                      aria-pressed={isPicked}
                      title={book.path}
                      onclick={() => onBookTap(book)}
                      ondblclick={() => onBookOpen(book)}
                      oncontextmenu={(event) => onBookContextMenu(event, book)}
                      onpointerdown={(event) => startBookPress(event, book)}
                      onpointermove={moveBookPress}
                      onpointerup={endBookPress}
                      onpointercancel={cancelBookPress}
                    >
                      {#if selecting}
                        <span class="select-check" class:checked={isPicked} aria-hidden="true">
                          {#if isPicked}{@render icon("check", 14)}{/if}
                        </span>
                      {/if}
                      <span class="row-title">{titleFromPath(book.path)}</span>
                      <span class="row-format">
                        {@render formatIcon(book.format, 15)}
                        {formatFormat(book.format)}
                      </span>
                      <span class="size">{formatBytes(book.size)}</span>
                      <span class="added">{formatAdded(book.addedAt)}</span>
                    </button>
                    {#if isCloudOnly(book)}
                      {@render downloadBadge(book)}
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}

        <aside class="overview" class:collapsed={overviewCollapsed} aria-label="Details">
          <div class="overview-expanded" aria-hidden={overviewCollapsed} inert={overviewCollapsed}>
            <div class="overview-tools">
              <button
                class="icon-button subtle"
                type="button"
                onclick={toggleOverview}
                aria-label="Collapse details"
                aria-expanded={!overviewCollapsed}
                title="Collapse details"
              >
                {@render icon("chevronRight", 18)}
              </button>
            </div>
            {#key selected?.hash ?? "summary"}
              <div
                class="overview-body"
                in:fade={{ duration: prefersReducedMotion.current ? 0 : 160 }}
              >
              {#if selected}
                {@const detailPreview = previews[selected.hash]}
                {@const selectedCollections = bookCollectionPaths(selected.hash)}
                <div class="detail-cover">
                  {@render coverContent(selected, detailPreview, "18px")}
                </div>
                <h2 class="detail-title">{titleFromPath(selected.path)}</h2>
                {#if canRead(selected.format)}
                  {#if isCloudOnly(selected)}
                    {@const selectedDownloading = !!downloadingHashes[selected.hash]}
                    <button
                      class="button primary read-button"
                      type="button"
                      onclick={() => void downloadBook(selected, true)}
                      disabled={selectedDownloading}
                    >
                      {#if selectedDownloading}
                        <span class="download-spinner" aria-hidden="true"></span>
                        Downloading…
                      {:else}
                        {@render icon("download", 16)} Download to read
                      {/if}
                    </button>
                  {:else}
                    <button class="button primary read-button" type="button" onclick={() => openBook(selected)}>
                      {@render icon("play", 16)} Read
                    </button>
                  {/if}
                {/if}
                {#if downloadError?.hash === selected.hash}
                  <p class="sync-error" role="alert">{downloadError.message}</p>
                {/if}
                {#if isAndroidDevice && !isCloudOnly(selected)}
                  <button
                    class="collection-action share-action"
                    type="button"
                    onclick={() => void shareBook(selected)}
                    disabled={sharingBook === selected.hash}
                  >
                    {@render icon("share", 15)}
                    {sharingBook === selected.hash ? "Sharing…" : "Share…"}
                  </button>
                {/if}
                <dl class="facts">
                  <div><dt>Format</dt><dd>{formatName(selected.format)}</dd></div>
                  <div><dt>Size</dt><dd>{formatBytes(selected.size)}</dd></div>
                  <div><dt>Added</dt><dd>{formatAdded(selected.addedAt)}</dd></div>
                  <div><dt>Hash</dt><dd class="mono break">{selected.hash.slice(0, 16)}…</dd></div>
                  <div><dt>Path</dt><dd class="mono break">{selected.path}</dd></div>
                </dl>
                <div class="detail-collections">
                  <p class="overview-label">Collections</p>
                  {#if selectedCollections.length > 0}
                    <p class="detail-collection-paths">{selectedCollections.join(" · ")}</p>
                  {/if}
                  <button
                    class="collection-action"
                    type="button"
                    onclick={() => openAddToCollection(selected)}
                  >
                    {@render icon("folderPlus", 15)} Add to collection
                  </button>
                  {#if activeCollection && bookInCollection(activeCollection.id, selected.hash)}
                    <button
                      class="collection-action"
                      type="button"
                      onclick={() => void removeBookFromActiveCollection(selected)}
                      disabled={collectionMembershipBusy === activeCollection.id}
                    >
                      {@render icon("folder", 15)} Remove from {activeCollection.name}
                    </button>
                  {/if}
                </div>
                {#if confirmRemove === selected.hash}
                  <div class="remove-confirm">
                    <p>Remove from your library? The file stays on disk.</p>
                    <div class="remove-actions">
                      <button
                        class="button danger"
                        type="button"
                        onclick={() => void removeSelected(selected)}
                        disabled={removing === selected.hash}
                      >
                        {removing === selected.hash ? "Removing…" : "Remove"}
                      </button>
                      <button
                        class="button ghost"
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
                    {@render icon("trash", 15)} Remove from library
                  </button>
                {/if}
              {:else}
                <p class="overview-label">Overview</p>
                <p class="overview-count">{books.length}</p>
                <p class="overview-count-label">
                  {books.length === 1 ? "book" : "books"} · {formatBytes(totalSize)} on this device
                </p>
                <p class="overview-hint">Click a book to see details. Double-click to read.</p>

                <div class="overview-section">
                  <p class="overview-label">Formats</p>
                  {#each FORMAT_ORDER.filter((format) => counts[format] > 0) as format (format)}
                    <p class="overview-format">
                      {@render formatIcon(format, 15)}
                      {formatName(format)}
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
              class="icon-button subtle"
              type="button"
              onclick={toggleOverview}
              aria-label="Expand details"
              aria-expanded={!overviewCollapsed}
              title="Expand details"
            >
              {@render icon("back", 18)}
            </button>
            <p class="rail-label">Details</p>
          </div>
        </aside>
      {/if}
    </div>

    {#if error || status}
      <footer
        class="messagebar"
        class:error={!!error}
        class:selection-lift={selecting && canSelectHere}
        role="status"
        aria-live="polite"
        in:fly={{ y: prefersReducedMotion.current ? 0 : 8, duration: prefersReducedMotion.current ? 0 : 180 }}
        out:fade={{ duration: prefersReducedMotion.current ? 0 : 140 }}
      >
        {@render icon(error ? "alert" : "check", 16)}
        <span class="message-text">{error ?? status}</span>
        <button class="icon-button subtle message-close" type="button" aria-label="Dismiss message" onclick={() => { error = null; status = null; }}>
          {@render icon("close", 14)}
        </button>
      </footer>
    {/if}

    <button
      class="fab"
      type="button"
      onclick={importFiles}
      disabled={importing}
      aria-label="Import books"
      title="Import books"
    >
      {@render icon("plus", 22)}
    </button>

    <nav class="bottom-nav" aria-label="Primary">
      <button
        class="bottom-item"
        class:active={navSection === "library"}
        type="button"
        aria-pressed={navSection === "library"}
        onclick={openLibrary}
      >
        {@render icon("home", 20)}
        <span>Library</span>
      </button>
      <button
        class="bottom-item"
        class:active={navSection === "continue"}
        type="button"
        aria-pressed={navSection === "continue"}
        onclick={openContinue}
      >
        {@render icon("clock", 20)}
        <span>Continue</span>
      </button>
      <button
        class="bottom-item"
        class:active={navSection === "collections"}
        type="button"
        aria-pressed={navSection === "collections"}
        onclick={openCollections}
      >
        {@render icon("folder", 20)}
        <span>Collections</span>
      </button>
      <button
        class="bottom-item"
        type="button"
        onclick={() => (settingsSheetOpen = true)}
      >
        {@render icon("sliders", 20)}
        <span>Settings</span>
      </button>
    </nav>

    {#if selecting && canSelectHere}
      <div class="selection-bar" role="region" aria-label="Selection actions">
        <span class="selection-count" aria-live="polite">{selectedHashes.length} selected</span>
        <div class="selection-actions">
          <button
            class="selection-action"
            type="button"
            onclick={toggleAllVisible}
            disabled={visible.length === 0}
          >
            {allVisibleSelected ? "Deselect all" : "Select all"}
          </button>
          {#if isAndroidDevice}
            <button
              class="selection-action"
              type="button"
              onclick={() => void shareSelected()}
              disabled={selectedHashes.length === 0 ||
                shareableSelected.length === 0 ||
                sharingSelected}
              title={selectedHashes.length > 0 && shareableSelected.length === 0
                ? "Download the selected books first to share them."
                : "Share selected books"}
            >
              {@render icon("share", 16)}
              {sharingSelected ? "Sharing…" : "Share"}
            </button>
          {/if}
          <button
            class="selection-action danger"
            type="button"
            onclick={() => (confirmBulkDelete = true)}
            disabled={selectedHashes.length === 0}
          >
            {@render icon("trash", 16)}
            Delete
          </button>
        </div>
        <button
          class="icon-button selection-cancel"
          type="button"
          onclick={exitSelection}
          aria-label="Cancel selection"
          title="Cancel (Esc)"
        >
          {@render icon("close", 18)}
        </button>
        {#if isAndroidDevice && selectedHashes.length > 0 && shareableSelected.length === 0}
          <span class="selection-hint">Download the selected books first to share them.</span>
        {/if}
      </div>
    {/if}
  </section>
</div>

{#if settingsSheetOpen}
  <button class="scrim" type="button" aria-label="Close settings" onclick={() => (settingsSheetOpen = false)}></button>
  <div class="sheet settings-sheet" role="dialog" aria-modal="true" aria-label="Settings">
    <header class="sheet-head">
      <h2>Settings</h2>
      <button class="icon-button" type="button" onclick={() => (settingsSheetOpen = false)} aria-label="Close settings">
        {@render icon("close", 18)}
      </button>
    </header>
    <div class="option-row">
      <span class="option-label">Appearance</span>
      {@render themeControl()}
    </div>
    <div class="option-row">
      <span class="option-label">Sync</span>
      <button class="button ghost wide" type="button" onclick={() => { settingsSheetOpen = false; void openSync(); }}>
        {@render icon("sync", 16)}
        {syncInfo?.configured ? `Signed in as ${syncInfo.username}` : "Set up sync"}
      </button>
    </div>
    <p class="sheet-note">Books, progress and notes live on this device. Sync is optional and works over your own network.</p>
  </div>
{/if}

{#if syncOpen}
  <button class="scrim" type="button" aria-label="Close sync" onclick={closeSync}></button>
  <div class="sheet sync-dialog" role="dialog" aria-modal="true" aria-label="Sync">
    <header class="sheet-head">
      <div>
        <h2>Sync</h2>
        <p class="sheet-sub">Your own server, over LAN · local-first</p>
      </div>
      <button class="icon-button" type="button" onclick={closeSync} aria-label="Close sync" title="Close">
        {@render icon("close", 18)}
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
          class="button primary"
          type="button"
          onclick={() => void runSync(true)}
          disabled={syncBusy}
        >
          {@render icon("sync", 16)}
          {syncBusy ? "Syncing…" : "Sync now"}
        </button>
        <button
          class="button ghost"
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
        <label class="field">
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
        <label class="field">
          <span>Username</span>
          <input
            type="text"
            bind:value={syncUsername}
            disabled={syncBusy}
            autocomplete="username"
            spellcheck="false"
          />
        </label>
        <label class="field">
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
          Both devices need the same server and account. Run <code>spectacles-sync</code> on one
          machine, create an account there, then sign in with it on your other devices.
        </p>
        <div class="sync-actions">
          <button class="button primary" type="submit" disabled={syncBusy}>
            {syncBusy ? "Signing in…" : "Sign in"}
          </button>
          <button
            class="button ghost"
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
  {@const sheetCollections = bookCollectionPaths(book.hash)}
  <button
    class="scrim"
    type="button"
    aria-label="Close book details"
    onclick={() => (sheetBook = null)}
  ></button>
  <div class="sheet book-sheet" role="dialog" aria-modal="true" aria-label="Book details">
    <header class="book-sheet-head">
      <div class="book-sheet-cover">
        {@render coverContent(book, sheetPreview, "13px")}
      </div>
      <div class="book-sheet-id">
        <h2 class="detail-title">{titleFromPath(book.path)}</h2>
        <p class="book-sheet-meta">{formatName(book.format)} · {formatBytes(book.size)}</p>
      </div>
      <button
        class="icon-button"
        type="button"
        onclick={() => (sheetBook = null)}
        aria-label="Close book details"
        title="Close"
      >
        {@render icon("close", 18)}
      </button>
    </header>
    {#if canRead(book.format)}
      {#if isCloudOnly(book) || downloadingHashes[book.hash]}
        <button
          class="button primary large read-button"
          type="button"
          onclick={readFromSheet}
          disabled={!!downloadingHashes[book.hash]}
        >
          {#if downloadingHashes[book.hash]}
            <span class="download-spinner" aria-hidden="true"></span>
            Downloading…
          {:else}
            {@render icon("download", 16)} Download to read
          {/if}
        </button>
      {:else}
        <button class="button primary large read-button" type="button" onclick={readFromSheet}>
          {@render icon("play", 16)} Read
        </button>
      {/if}
    {/if}
    {#if downloadError?.hash === book.hash}
      <p class="sync-error" role="alert">{downloadError.message}</p>
    {/if}
    <div class="book-sheet-actions">
      {#if isAndroidDevice && !isCloudOnly(book)}
        <button
          class="collection-action"
          type="button"
          onclick={() => void shareBook(book)}
          disabled={sharingBook === book.hash}
        >
          {@render icon("share", 15)}
          {sharingBook === book.hash ? "Sharing…" : "Share…"}
        </button>
      {/if}
      <button class="collection-action" type="button" onclick={() => selectMultipleFromSheet(book)}>
        {@render icon("select", 15)} Select multiple
      </button>
    </div>
    {#if shareError}
      <p class="sync-error book-sheet-error" role="alert">{shareError}</p>
    {/if}
    <dl class="facts">
      <div><dt>Added</dt><dd>{formatAdded(book.addedAt)}</dd></div>
      <div><dt>Hash</dt><dd class="mono break">{book.hash.slice(0, 16)}…</dd></div>
      <div><dt>Path</dt><dd class="mono break">{book.path}</dd></div>
    </dl>
    <div class="detail-collections">
      <p class="overview-label">Collections</p>
      {#if sheetCollections.length > 0}
        <p class="detail-collection-paths">{sheetCollections.join(" · ")}</p>
      {/if}
      <button class="collection-action" type="button" onclick={() => openAddToCollection(book)}>
        {@render icon("folderPlus", 15)} Add to collection
      </button>
      {#if activeCollection && bookInCollection(activeCollection.id, book.hash)}
        <button
          class="collection-action"
          type="button"
          onclick={() => void removeBookFromActiveCollection(book)}
          disabled={collectionMembershipBusy === activeCollection.id}
        >
          {@render icon("folder", 15)} Remove from {activeCollection.name}
        </button>
      {/if}
    </div>
    {#if confirmRemove === book.hash}
      <div class="remove-confirm">
        <p>Remove from your library? The file stays on disk.</p>
        <div class="remove-actions">
          <button
            class="button danger"
            type="button"
            onclick={() => void removeSelected(book)}
            disabled={removing === book.hash}
          >
            {removing === book.hash ? "Removing…" : "Remove"}
          </button>
          <button
            class="button ghost"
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
        {@render icon("trash", 15)} Remove from library
      </button>
    {/if}
  </div>
{/if}

{#if addToCollection}
  {@const addBook = addToCollection}
  <button
    class="scrim"
    type="button"
    aria-label="Close collections"
    onclick={() => closeAddToCollection()}
  ></button>
  <div
    class="sheet add-to-collection-sheet"
    role="dialog"
    aria-modal="true"
    aria-label={`Collections for ${titleFromPath(addBook.path)}`}
  >
    <header class="sheet-head">
      <div>
        <h2>Add to collection</h2>
        <p class="sheet-sub">{titleFromPath(addBook.path)}</p>
      </div>
      <button
        class="icon-button"
        type="button"
        onclick={() => closeAddToCollection()}
        aria-label="Close collections"
        title="Close"
      >
        {@render icon("close", 18)}
      </button>
    </header>
    {#if addToCollectionError}
      <p class="sync-error" role="alert">{addToCollectionError}</p>
    {/if}
    {#if flatCollections.length === 0}
      <p class="notes-empty">No folders yet. Create one to group this book.</p>
    {:else}
      <ul class="collection-checks">
        {#each flatCollections as item (item.collection.id)}
          {@const inCollection = bookInCollection(item.collection.id, addBook.hash)}
          <li>
            <label
              class="collection-check"
              class:checked={inCollection}
              style="--depth: {Math.min(item.depth, 4)}"
            >
              <input
                type="checkbox"
                checked={inCollection}
                disabled={collectionMembershipBusy === item.collection.id}
                onchange={() => void toggleBookInCollection(item.collection.id, addBook.hash)}
              />
              {@render icon("folder", 16)}
              <span>{item.collection.name}</span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
    <button
      class="button ghost wide"
      type="button"
      onclick={() => openCollectionDialog({ mode: "create", parentId: null })}
    >
      {@render icon("folderPlus", 16)} New folder
    </button>
  </div>
{/if}

{#if collectionDialog}
  {@const dialog = collectionDialog}
  <button
    class="scrim top"
    type="button"
    aria-label="Close folder dialog"
    onclick={() => closeCollectionDialog()}
  ></button>
  <div
    class="sheet collection-dialog"
    role="dialog"
    aria-modal="true"
    aria-label={dialog.mode === "create" ? "New folder" : "Rename folder"}
  >
    <header class="sheet-head">
      <div>
        <h2>{dialog.mode === "create" ? (dialog.parentId ? "New subfolder" : "New folder") : "Rename folder"}</h2>
        {#if dialog.mode === "create" && dialog.parentId}
          <p class="sheet-sub">
            Inside {collections.find((item) => item.id === dialog.parentId)?.name ?? "folder"}
          </p>
        {/if}
      </div>
      <button
        class="icon-button"
        type="button"
        onclick={() => closeCollectionDialog()}
        aria-label="Close"
        disabled={dialog.busy}
      >
        {@render icon("close", 18)}
      </button>
    </header>
    <form
      class="collection-form"
      onsubmit={(event) => {
        event.preventDefault();
        void submitCollectionDialog();
      }}
    >
      <label class="field">
        <span>Folder name</span>
        <input
          bind:this={collectionInputEl}
          type="text"
          bind:value={collectionDialogName}
          maxlength="200"
          placeholder="e.g. Research"
          autocomplete="off"
          spellcheck="false"
          disabled={dialog.busy}
        />
      </label>
      {#if dialog.error}
        <p class="sync-error" role="alert">{dialog.error}</p>
      {/if}
      <div class="sync-actions">
        <button class="button primary" type="submit" disabled={dialog.busy}>
          {dialog.busy ? "Saving…" : dialog.mode === "create" ? "Create" : "Save"}
        </button>
        <button
          class="button ghost"
          type="button"
          onclick={() => closeCollectionDialog()}
          disabled={dialog.busy}
        >
          Cancel
        </button>
      </div>
    </form>
  </div>
{/if}

{#if deleteCollectionTarget}
  {@const target = deleteCollectionTarget}
  <button
    class="scrim top"
    type="button"
    aria-label="Close delete confirmation"
    onclick={() => (deleteCollectionTarget = null)}
  ></button>
  <div
    class="sheet collection-dialog"
    role="alertdialog"
    aria-modal="true"
    aria-label={`Delete ${target.name}`}
  >
    <header class="sheet-head">
      <h2>Delete folder?</h2>
      <button
        class="icon-button"
        type="button"
        onclick={() => (deleteCollectionTarget = null)}
        aria-label="Close"
        disabled={deletingCollection}
      >
        {@render icon("close", 18)}
      </button>
    </header>
    <p class="sheet-note collection-delete-note">
      “{target.name}” and its subfolders will be deleted. Books stay in your library — only their
      folder assignments are removed.
    </p>
    <div class="sync-actions">
      <button
        class="button danger"
        type="button"
        onclick={() => void confirmDeleteCollection()}
        disabled={deletingCollection}
      >
        {deletingCollection ? "Deleting…" : "Delete folder"}
      </button>
      <button
        class="button ghost"
        type="button"
        onclick={() => (deleteCollectionTarget = null)}
        disabled={deletingCollection}
      >
        Cancel
      </button>
    </div>
  </div>
{/if}

{#if confirmBulkDelete}
  {@const bulkCount = selectedHashes.length}
  <button
    class="scrim top"
    type="button"
    aria-label="Close delete confirmation"
    onclick={closeBulkDelete}
    disabled={bulkBusy}
  ></button>
  <div
    class="sheet collection-dialog bulk-delete-sheet"
    role="alertdialog"
    aria-modal="true"
    aria-label="Delete selected books"
  >
    <header class="sheet-head">
      <h2>Delete {plural(bulkCount, "book")}?</h2>
      <button
        class="icon-button"
        type="button"
        onclick={closeBulkDelete}
        aria-label="Close"
        disabled={bulkBusy}
      >
        {@render icon("close", 18)}
      </button>
    </header>
    <p class="sheet-note collection-delete-note">
      {bulkCount === 1 ? "It" : "They"} will be removed from your library and synced devices. Original
      files on your computer are not deleted — cloud-only items are just removed from the list.
    </p>
    <div class="sync-actions">
      <button
        class="button danger"
        type="button"
        onclick={() => void confirmDeleteSelected()}
        disabled={bulkBusy || bulkCount === 0}
      >
        {bulkBusy ? "Deleting…" : bulkCount === 1 ? "Delete book" : `Delete ${bulkCount} books`}
      </button>
      <button class="button ghost" type="button" onclick={closeBulkDelete} disabled={bulkBusy}>
        Cancel
      </button>
    </div>
  </div>
{/if}

{/if}

{#if reading && confirmRemove === reading.hash}
  <button
    class="scrim top"
    type="button"
    aria-label="Close remove confirmation"
    onclick={() => (confirmRemove = null)}
  ></button>
  <div
    class="sheet collection-dialog reader-remove-sheet"
    role="alertdialog"
    aria-modal="true"
    aria-label={`Remove ${titleFromPath(reading.path)}`}
  >
    <header class="sheet-head">
      <h2>Remove from library?</h2>
      <button
        class="icon-button"
        type="button"
        onclick={() => (confirmRemove = null)}
        aria-label="Close"
        disabled={removing === reading.hash}
      >
        {@render icon("close", 18)}
      </button>
    </header>
    <p class="sheet-note collection-delete-note">
      “{titleFromPath(reading.path)}” will be removed from your library. The file stays on disk.
    </p>
    <div class="sync-actions">
      <button
        class="button danger"
        type="button"
        onclick={() => {
          if (reading) void removeSelected(reading);
        }}
        disabled={removing === reading.hash}
      >
        {removing === reading.hash ? "Removing…" : "Remove"}
      </button>
      <button
        class="button ghost"
        type="button"
        onclick={() => (confirmRemove = null)}
        disabled={removing === reading.hash}
      >
        Cancel
      </button>
    </div>
  </div>
{/if}

{#if bookMenu}
  {@const menuBook = bookMenu.book}
  <div
    class="book-menu"
    class:touch={bookMenu.touch}
    role="menu"
    aria-label={`Actions for ${titleFromPath(menuBook.path)}`}
    tabindex="-1"
    bind:this={bookMenuEl}
    style={bookMenu.touch ? undefined : `left: ${bookMenu.x}px; top: ${bookMenu.y}px`}
    onkeydown={onBookMenuKeydown}
  >
    <button class="book-menu-item" role="menuitem" type="button" onclick={() => readFromBookMenu(menuBook)}>
      {@render icon("play", 16)}
      <span>Read</span>
    </button>
    <button class="book-menu-item" role="menuitem" type="button" onclick={() => detailsFromBookMenu(menuBook)}>
      {@render icon("book", 16)}
      <span>Book details</span>
    </button>
    <button class="book-menu-item" role="menuitem" type="button" onclick={() => collectionsFromBookMenu(menuBook)}>
      {@render icon("folderPlus", 16)}
      <span>Add to collection</span>
    </button>
    {#if activeCollection && bookInCollection(activeCollection.id, menuBook.hash)}
      <button
        class="book-menu-item"
        role="menuitem"
        type="button"
        onclick={() => removeFromActiveCollectionFromMenu(menuBook)}
      >
        {@render icon("folder", 16)}
        <span>Remove from {activeCollection.name}</span>
      </button>
    {/if}
    <button
      class="book-menu-item"
      role="menuitem"
      type="button"
      onclick={() => selectMultipleFromMenu(menuBook)}
    >
      {@render icon("select", 16)}
      <span>Select multiple</span>
    </button>
    {#if isAndroidDevice && !isCloudOnly(menuBook)}
      <button
        class="book-menu-item"
        role="menuitem"
        type="button"
        onclick={() => shareFromBookMenu(menuBook)}
        disabled={sharingBook === menuBook.hash}
      >
        {@render icon("share", 16)}
        <span>{sharingBook === menuBook.hash ? "Sharing…" : "Share…"}</span>
      </button>
    {/if}
    {#if isCloudOnly(menuBook)}
      <button
        class="book-menu-item"
        role="menuitem"
        type="button"
        onclick={() => {
          closeBookMenu(false);
          void downloadBook(menuBook);
        }}
        disabled={!!downloadingHashes[menuBook.hash]}
      >
        {@render icon("download", 16)}
        <span>{downloadingHashes[menuBook.hash] ? "Downloading…" : "Download for offline"}</span>
      </button>
    {/if}
    <button class="book-menu-item danger" role="menuitem" type="button" onclick={() => removeFromBookMenu(menuBook)}>
      {@render icon("trash", 16)}
      <span>Remove from library</span>
    </button>
  </div>
{/if}

{#if collectionMenu}
  {@const menuCollection = collectionMenu.collection}
  <div
    class="book-menu collection-menu"
    role="menu"
    aria-label={`Actions for ${menuCollection.name}`}
    tabindex="-1"
    bind:this={collectionMenuEl}
    style={`left: ${collectionMenu.x}px; top: ${collectionMenu.y}px`}
    onkeydown={onCollectionMenuKeydown}
  >
    <button
      class="book-menu-item"
      role="menuitem"
      type="button"
      onclick={() => newSubfolderFromMenu(menuCollection)}
    >
      {@render icon("folderPlus", 16)}
      <span>New subfolder</span>
    </button>
    <button
      class="book-menu-item"
      role="menuitem"
      type="button"
      onclick={() => renameCollectionFromMenu(menuCollection)}
    >
      {@render icon("edit", 16)}
      <span>Rename</span>
    </button>
    <button
      class="book-menu-item danger"
      role="menuitem"
      type="button"
      onclick={() => deleteCollectionFromMenu(menuCollection)}
    >
      {@render icon("trash", 16)}
      <span>Delete</span>
    </button>
  </div>
{/if}
</div>

<style>
  :global(body) {
    overflow: hidden;
  }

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

  /* ---------- Shared controls ---------- */

  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 38px;
    padding: 0 16px;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-m);
    background: var(--raised);
    color: var(--ink);
    font-size: 14px;
    font-weight: 600;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out),
      box-shadow var(--dur-fast) ease;
  }

  .button:hover:not(:disabled) {
    border-color: var(--line-strong);
    background: var(--surface);
    box-shadow: var(--shadow-1);
  }

  .button:active:not(:disabled) {
    transform: scale(0.97);
  }

  .button:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .button.primary {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
  }

  .button.primary:hover:not(:disabled) {
    background: var(--accent-strong);
    box-shadow: var(--shadow-2);
  }

  .button.ghost {
    border-color: transparent;
    background: transparent;
  }

  .button.ghost:hover:not(:disabled) {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
    box-shadow: none;
  }

  .button.danger {
    border-color: transparent;
    background: var(--danger);
    color: #fff;
  }

  .button.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--danger) 85%, black);
  }

  .button.large {
    height: 48px;
    padding: 0 24px;
    font-size: 15px;
    border-radius: var(--r-m);
  }

  .button.wide {
    width: 100%;
    justify-content: flex-start;
  }

  .icon-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 38px;
    height: 38px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--r-m);
    background: transparent;
    color: var(--ink-2);
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .icon-button:hover:not(:disabled) {
    background: color-mix(in srgb, var(--ink) 7%, transparent);
    color: var(--ink);
  }

  .icon-button:active:not(:disabled) {
    transform: scale(0.92);
  }

  .icon-button:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .icon-button.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .icon-button.subtle {
    width: 32px;
    height: 32px;
    border-radius: var(--r-s);
  }

  .text-button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 38px;
    padding: 0 13px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: transparent;
    color: var(--ink);
    font-size: 13.5px;
    font-weight: 600;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .text-button:hover:not(:disabled) {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }

  .text-button:active:not(:disabled) {
    transform: scale(0.97);
  }

  .text-button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .text-button.primary {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
  }

  .text-button.primary:hover:not(:disabled) {
    background: var(--accent-strong);
  }

  .count-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: var(--r-pill);
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 11px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .text-action {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font-size: 13.5px;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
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

  /* ---------- Shell ---------- */

  .shell {
    display: flex;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
  }

  .sidebar {
    position: relative;
    flex: none;
    width: 232px;
    overflow: hidden;
    background: var(--surface);
    border-right: 1px solid var(--line);
  }

  .sidebar.collapsed {
    width: 60px;
  }

  .sidebar-expanded {
    display: flex;
    flex-direction: column;
    width: 232px;
    height: 100%;
    min-height: 0;
    transition:
      opacity 120ms ease,
      transform 220ms var(--ease-spring);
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
    width: 60px;
    opacity: 0;
    pointer-events: none;
    transform: translateX(10px);
    transition:
      opacity 120ms ease,
      transform 220ms var(--ease-spring);
  }

  .sidebar.collapsed .sidebar-rail {
    opacity: 1;
    pointer-events: auto;
    transform: translateX(0);
    transition:
      opacity 140ms ease 50ms,
      transform 220ms var(--ease-spring);
  }

  .brand {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 18px 14px 14px 18px;
  }

  .brand-text {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .brand-mark {
    display: inline-flex;
    color: var(--accent);
  }

  .wordmark {
    font-size: 18px;
    font-weight: 800;
    letter-spacing: -0.02em;
  }

  .rail-brand {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 60px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--accent);
    cursor: pointer;
    transition: background var(--dur-fast) ease;
  }

  .rail-brand:hover {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }

  .side-nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 12px;
  }

  .side-nav.formats {
    margin-top: 8px;
    overflow-y: auto;
  }

  .nav-label {
    margin: 10px 10px 6px;
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 9px 11px;
    border: 0;
    border-radius: var(--r-m);
    background: transparent;
    color: var(--ink-2);
    font-size: 14px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  .nav-item:hover {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
    color: var(--ink);
  }

  .nav-item.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .nav-count {
    margin-left: auto;
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    opacity: 0.7;
  }

  .sync-dot {
    width: 7px;
    height: 7px;
    margin-left: auto;
    border-radius: 50%;
    background: var(--accent);
  }

  .rail-nav {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 10px 0;
  }

  .rail-item {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    padding: 0;
    border: 0;
    border-radius: var(--r-m);
    background: transparent;
    color: var(--ink-2);
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .rail-item:hover {
    background: color-mix(in srgb, var(--ink) 7%, transparent);
    color: var(--ink);
  }

  .rail-item.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .rail-item:active {
    transform: scale(0.92);
  }

  .sidebar-foot {
    margin-top: auto;
    padding: 14px;
    border-top: 1px solid var(--line);
  }

  .theme-seg {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: var(--r-m);
    background: var(--sunken);
  }

  .theme-seg button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    flex: 1;
    height: 32px;
    padding: 0 6px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-2);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .theme-seg button:hover {
    color: var(--ink);
  }

  .theme-seg button.active {
    background: var(--raised);
    color: var(--ink);
    box-shadow: var(--shadow-1);
  }

  /* ---------- Main pane ---------- */

  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    max-width: 100%;
  }

  .topbar {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-width: 0;
    padding: 16px clamp(16px, 2.4vw, 28px) 12px;
  }

  .topbar-left {
    display: flex;
    flex: 1;
    align-items: baseline;
    gap: 12px;
    min-width: 0;
  }

  .view-title {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: 24px;
    font-weight: 800;
    letter-spacing: -0.02em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .view-count {
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
    white-space: nowrap;
  }

  .controls {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 38px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--raised);
    color: var(--ink-3);
    transition:
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .search:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--focus);
  }

  .search input {
    width: 170px;
    border: 0;
    background: transparent;
    color: var(--ink);
    font-size: 13.5px;
    outline: none;
  }

  .search input::placeholder {
    color: var(--ink-3);
  }

  .search-toggle {
    display: none;
  }

  .sort {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 38px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--raised);
    color: var(--ink-2);
  }

  .sort select {
    border: 0;
    background: transparent;
    color: var(--ink);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
  }

  .view-switch {
    display: inline-flex;
    gap: 2px;
    padding: 3px;
    border-radius: var(--r-m);
    background: var(--sunken);
  }

  .view-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .view-button:hover {
    color: var(--ink);
  }

  .view-button.active {
    background: var(--raised);
    color: var(--ink);
    box-shadow: var(--shadow-1);
  }

  .sync-status {
    position: relative;
  }

  .sync-status.on {
    color: var(--accent);
  }

  .sync-status .count-badge {
    position: absolute;
    top: 2px;
    right: 2px;
    min-width: 15px;
    height: 15px;
    font-size: 9.5px;
  }

  .filter-row {
    display: none;
    gap: 8px;
    padding: 0 clamp(16px, 2.4vw, 28px) 12px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .filter-row::-webkit-scrollbar {
    display: none;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex: none;
    height: 34px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-pill);
    background: var(--raised);
    color: var(--ink-2);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      border-color var(--dur-fast) ease;
  }

  .chip:hover {
    color: var(--ink);
    border-color: var(--line-strong);
  }

  .chip.active {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
  }

  .chip-count {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    opacity: 0.7;
  }

  .workspace {
    position: relative;
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
    max-width: 100%;
  }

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
    background: var(--accent);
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
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 18px;
    padding: 32px clamp(16px, 4vw, 48px);
    text-align: center;
    overflow-y: auto;
  }

  .empty-art {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 10px;
    height: 120px;
    margin-bottom: 6px;
  }

  .empty-book {
    width: 64px;
    border-radius: 6px;
    box-shadow: var(--cover-shadow);
  }

  .empty-book.b1 {
    height: 96px;
    background: linear-gradient(160deg, #2f6f5f, #1d4a3f);
    transform: rotate(-4deg);
  }

  .empty-book.b2 {
    height: 116px;
    background: linear-gradient(160deg, #d9a83c, #b3801f);
  }

  .empty-book.b3 {
    height: 88px;
    background: linear-gradient(160deg, #5a6b7d, #3d4a59);
    transform: rotate(4deg);
  }

  .empty h2 {
    margin: 0;
    font-size: clamp(26px, 3.4vw, 34px);
    font-weight: 800;
    letter-spacing: -0.02em;
  }

  .lede {
    margin: 0;
    max-width: 44ch;
    font-size: 15px;
    line-height: 1.6;
    color: var(--ink-2);
  }

  /* ---------- Download badge (cloud-only rows) ---------- */

  .gallery > li,
  .rows > li,
  .queue-wrap,
  .hero-cover-wrap {
    position: relative;
  }

  .download-badge {
    position: absolute;
    top: 8px;
    right: 8px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 999px;
    background: var(--overlay);
    color: var(--accent);
    box-shadow: var(--shadow-1);
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .download-badge:hover:not(:disabled) {
    background: var(--accent);
    color: var(--on-accent);
  }

  .download-badge:active:not(:disabled) {
    transform: scale(0.93);
  }

  .download-badge:disabled {
    cursor: default;
  }

  .download-spinner {
    display: inline-block;
    flex: none;
    width: 16px;
    height: 16px;
    border: 2px solid color-mix(in srgb, currentColor 28%, transparent);
    border-top-color: currentColor;
    border-radius: 50%;
    animation: download-spin 700ms linear infinite;
  }

  @keyframes download-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .hero-cover-wrap {
    flex: none;
    width: 108px;
  }

  .hero-cover-wrap .hero-cover {
    width: 100%;
  }

  .queue-card.has-download {
    padding-right: 44px;
  }

  .queue-wrap .download-badge {
    top: 50%;
    right: 10px;
    width: 28px;
    height: 28px;
    transform: translateY(-50%);
  }

  .queue-wrap .download-badge:active:not(:disabled) {
    transform: translateY(-50%) scale(0.93);
  }

  .row.has-download {
    padding-right: 52px;
  }

  .rows > li > .download-badge {
    top: 50%;
    right: 10px;
    transform: translateY(-50%);
  }

  .rows > li > .download-badge:active:not(:disabled) {
    transform: translateY(-50%) scale(0.93);
  }

  /* ---------- Continue hero ---------- */

  .continue-hero {
    display: flex;
    align-items: center;
    gap: 24px;
    min-width: 0;
    max-width: 100%;
    margin: 0 0 28px;
    padding: 22px;
    border-radius: var(--r-l);
    background: var(--surface);
    border: 1px solid var(--line);
    box-shadow: var(--shadow-1);
  }

  .hero-cover {
    position: relative;
    flex: none;
    width: 108px;
    aspect-ratio: 2 / 3;
    padding: 0;
    border: 0;
    border-radius: var(--r-s);
    overflow: hidden;
    background: var(--sunken);
    box-shadow: var(--cover-shadow);
    cursor: pointer;
    transition: transform var(--dur-med) var(--ease-out), box-shadow var(--dur-med) ease;
  }

  .hero-cover:hover {
    transform: translateY(-3px);
    box-shadow: var(--shadow-2);
  }

  .hero-info {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
  }

  .hero-eyebrow {
    margin: 0;
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--accent);
  }

  .hero-title {
    display: -webkit-box;
    max-width: 100%;
    margin: 0;
    overflow: hidden;
    font-family: var(--f-book);
    font-size: clamp(20px, 2.4vw, 27px);
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.01em;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .hero-meta {
    margin: 0;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-2);
  }

  .hero-progress {
    width: min(280px, 100%);
    height: 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--ink) 10%, transparent);
    overflow: hidden;
  }

  .hero-progress span {
    display: block;
    height: 100%;
    border-radius: 4px;
    background: var(--accent);
    transition: width 200ms ease;
  }

  .hero-queue {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: none;
    width: 220px;
    min-width: 0;
  }

  .queue-wrap {
    min-width: 0;
  }

  .queue-card {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-width: 0;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--raised);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .queue-card:hover {
    border-color: var(--line-strong);
    box-shadow: var(--shadow-1);
    transform: translateY(-1px);
  }

  .queue-cover {
    position: relative;
    flex: none;
    width: 36px;
    aspect-ratio: 2 / 3;
    border-radius: 4px;
    overflow: hidden;
    background: var(--sunken);
  }

  .queue-info {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .queue-title {
    overflow: hidden;
    font-size: 13px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .queue-meta {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  /* ---------- Gallery ---------- */

  .gallery-pane {
    flex: 1;
    min-width: 0;
    max-width: 100%;
    padding: 8px clamp(16px, 2.4vw, 28px) 32px;
    overflow-x: hidden;
    overflow-y: auto;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 26px 20px;
    margin: 0;
    padding: 0;
    list-style: none;
    align-content: start;
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 9px;
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }

  .tile-cover {
    position: relative;
    display: block;
    aspect-ratio: 2 / 3;
    width: 100%;
    overflow: hidden;
    border-radius: var(--r-s);
    background: var(--sunken);
    box-shadow: var(--cover-shadow);
    transition:
      transform var(--dur-med) var(--ease-out),
      box-shadow var(--dur-med) ease;
  }

  .tile:hover .tile-cover {
    transform: translateY(-4px);
    box-shadow: var(--shadow-2);
  }

  .tile:active .tile-cover {
    transform: translateY(-1px) scale(0.99);
  }

  .tile.selected .tile-cover {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  /* ---------- Multi-select ---------- */

  .select-check {
    position: absolute;
    top: 8px;
    left: 8px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: 1.5px solid var(--line-strong);
    border-radius: 7px;
    background: var(--overlay);
    color: var(--on-accent);
    box-shadow: var(--shadow-1);
    pointer-events: none;
    transition:
      background var(--dur-fast) ease,
      border-color var(--dur-fast) ease,
      transform var(--dur-fast) var(--ease-out);
  }

  .select-check.checked {
    border-color: var(--accent);
    background: var(--accent);
  }

  .tile-cover img,
  .hero-cover img,
  .queue-cover img,
  .detail-cover img,
  .book-sheet-cover img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation: preview-in 240ms var(--ease-out);
    -webkit-user-drag: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }

  @keyframes preview-in {
    from {
      opacity: 0;
      transform: scale(1.03);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  .cover-fallback {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 12px;
    color: #fff;
  }

  .cover-fallback[data-format="epub"] {
    background: linear-gradient(160deg, #2f6f5f, #1d4a3f);
  }

  .cover-fallback[data-format="pdf"] {
    background: linear-gradient(160deg, #5a6b7d, #3d4a59);
  }

  .cover-fallback[data-format="markdown"] {
    background: linear-gradient(160deg, #d9a83c, #b3801f);
  }

  .cover-fallback[data-format="txt"] {
    background: linear-gradient(160deg, #8a7a6a, #6a5c4e);
  }

  .cover-fallback-title {
    font-family: var(--f-book);
    font-weight: 600;
    line-height: 1.25;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    overflow: hidden;
  }

  .cover-fallback-format {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    opacity: 0.8;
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

  .skeleton-line {
    display: block;
    width: 100%;
    height: 12px;
    border-radius: 6px;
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

  .tile-progress {
    position: absolute;
    bottom: 0;
    left: 0;
    height: 3px;
    background: var(--accent);
    transition: width 200ms ease;
  }

  .tile-title {
    display: -webkit-box;
    overflow: hidden;
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.35;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
    transition: color var(--dur-fast) ease;
  }

  .tile:hover .tile-title {
    color: var(--accent);
  }

  .tile-meta {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .no-matches {
    padding: 24px 0;
    font-size: 14px;
    color: var(--ink-2);
  }

  .no-matches p {
    margin: 0 0 10px;
  }

  /* ---------- List ---------- */

  .list-pane {
    flex: 1;
    min-width: 0;
    max-width: 100%;
    padding: 0 clamp(16px, 2.4vw, 28px) 32px;
    overflow-x: hidden;
    overflow-y: auto;
  }

  .columns,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 110px 90px 120px;
    align-items: center;
    column-gap: 14px;
  }

  .columns {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 10px 12px;
    background: var(--canvas);
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    width: 100%;
    padding: 12px;
    border: 0;
    border-radius: var(--r-m);
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) ease;
  }

  .row:hover {
    background: color-mix(in srgb, var(--ink) 5%, transparent);
  }

  .row.selected {
    background: var(--accent-soft);
  }

  .row.selecting {
    position: relative;
    padding-left: 46px;
  }

  .row.selecting.selected {
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }

  .row.selecting .select-check {
    top: 50%;
    left: 12px;
    transform: translateY(-50%);
  }

  .row-title {
    overflow: hidden;
    font-size: 14.5px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-format {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-2);
  }

  .row .size,
  .row .added {
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  /* ---------- Details panel ---------- */

  .overview {
    position: relative;
    flex: none;
    width: 320px;
    overflow: hidden;
    border-left: 1px solid var(--line);
    background: var(--surface);
  }

  .overview.collapsed {
    width: 48px;
  }

  .overview-expanded {
    display: flex;
    flex-direction: column;
    width: 320px;
    height: 100%;
    min-height: 0;
    transition:
      opacity 120ms ease,
      transform 220ms var(--ease-spring);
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
    padding: 12px 14px 0;
  }

  .overview-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 8px 22px 28px;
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
    padding-top: 12px;
    opacity: 0;
    pointer-events: none;
    transform: translateX(-10px);
    transition:
      opacity 120ms ease,
      transform 220ms var(--ease-spring);
  }

  .overview.collapsed .overview-rail {
    opacity: 1;
    pointer-events: auto;
    transform: translateX(0);
    transition:
      opacity 140ms ease 50ms,
      transform 220ms var(--ease-spring);
  }

  .rail-label {
    margin: 12px 0 0;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--ink-3);
    writing-mode: vertical-rl;
    user-select: none;
  }

  .overview-label {
    margin: 0 0 8px;
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .overview-count {
    margin: 0;
    font-size: 48px;
    font-weight: 800;
    line-height: 1;
    letter-spacing: -0.03em;
    font-variant-numeric: tabular-nums;
  }

  .overview-count-label {
    margin: 8px 0 0;
    font-size: 13px;
    color: var(--ink-2);
  }

  .overview-hint {
    margin: 18px 0 0;
    padding-top: 16px;
    border-top: 1px solid var(--line);
    font-size: 13px;
    line-height: 1.55;
    color: var(--ink-2);
  }

  .overview-section {
    margin-top: 22px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }

  .overview-format {
    display: flex;
    align-items: center;
    gap: 9px;
    margin: 0;
    padding: 6px 0;
    font-size: 13.5px;
    color: var(--ink-2);
  }

  .overview-format-count {
    margin-left: auto;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .overview-progress {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 8px 0;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: color var(--dur-fast) ease;
  }

  .overview-progress:hover {
    color: var(--accent);
  }

  .overview-progress-title {
    overflow: hidden;
    font-size: 13.5px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .overview-progress-value {
    flex: none;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .detail-cover {
    position: relative;
    aspect-ratio: 2 / 3;
    width: 160px;
    margin: 4px auto 18px;
    border-radius: var(--r-s);
    overflow: hidden;
    background: var(--sunken);
    box-shadow: var(--cover-shadow);
  }

  .detail-title {
    margin: 0 0 14px;
    font-family: var(--f-book);
    font-size: 19px;
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  .read-button {
    width: 100%;
    margin: 0 0 18px;
  }

  .facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
  }

  .facts div {
    display: grid;
    grid-template-columns: 60px minmax(0, 1fr);
    gap: 10px;
    align-items: baseline;
  }

  .facts dt {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .facts dd {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .facts dd.mono {
    font-family: var(--f-mono);
    font-size: 11.5px;
    color: var(--ink-2);
  }

  .break {
    word-break: break-all;
  }

  .remove-button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    align-self: flex-start;
    margin-top: 20px;
    padding: 6px 0;
    border: 0;
    background: transparent;
    color: var(--ink-3);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition: color var(--dur-fast) ease;
  }

  .remove-button:hover {
    color: var(--danger);
  }

  .remove-confirm {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-top: 20px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--raised);
  }

  .remove-confirm p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--ink-2);
  }

  .remove-actions {
    display: flex;
    gap: 8px;
  }

  /* ---------- Collections ---------- */

  .side-nav.collections {
    flex: 0 0 auto;
    min-height: 0;
    max-height: 34vh;
    margin-top: 6px;
    overflow-y: auto;
  }

  .nav-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .nav-head .nav-label {
    margin-bottom: 2px;
  }

  .collection-add {
    flex: none;
    margin-right: 2px;
  }

  .collection-tree {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .collection-row {
    display: flex;
    align-items: center;
    min-height: 34px;
    padding-left: calc(var(--depth, 0) * 14px);
    border-radius: var(--r-m);
  }

  .collection-row:hover {
    background: color-mix(in srgb, var(--ink) 5%, transparent);
  }

  .collection-row.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .collection-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
  }

  button.collection-toggle:hover {
    color: var(--ink);
  }

  .collection-select {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 34px;
    padding: 4px 2px;
    border: 0;
    background: transparent;
    color: inherit;
    font-size: 13.5px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .collection-select :global(svg) {
    flex: none;
    color: var(--ink-2);
  }

  .collection-row.active .collection-select :global(svg) {
    color: var(--accent);
  }

  .collection-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .collection-count {
    flex: none;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .collection-row.active .collection-count {
    color: var(--accent);
  }

  .collection-more {
    flex: none;
    width: 28px;
    height: 28px;
    opacity: 0.6;
  }

  .collection-row:hover .collection-more,
  .collection-more:focus-visible {
    opacity: 1;
  }

  .collections-empty {
    margin: 2px 10px 8px;
    font-size: 12px;
    line-height: 1.5;
    color: var(--ink-3);
  }

  .collections-page {
    flex: 1;
    min-width: 0;
    max-width: 100%;
    padding: 8px clamp(16px, 2.4vw, 28px) 32px;
    overflow-x: hidden;
    overflow-y: auto;
  }

  .collections-hint {
    margin: 0 0 14px;
    font-size: 13px;
    line-height: 1.5;
    color: var(--ink-3);
  }

  .collections-blank {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    min-height: 60%;
    padding: 40px 16px;
    text-align: center;
  }

  .collections-blank-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 64px;
    height: 64px;
    border-radius: 18px;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .collections-blank h2 {
    margin: 0;
    font-family: var(--f-book);
    font-size: clamp(22px, 2.4vw, 28px);
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .collections-blank .lede {
    max-width: 420px;
    margin: 0;
  }

  .collections-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .collection-card {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px 6px 4px calc(6px + var(--depth, 0) * 18px);
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--surface);
    transition:
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .collection-card:hover {
    border-color: var(--line-strong);
    box-shadow: var(--shadow-1);
  }

  .collection-card-main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 8px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) ease;
  }

  .collection-card-main:hover {
    background: color-mix(in srgb, var(--ink) 4%, transparent);
  }

  .collection-card-icon {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .collection-card-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .collection-card-name {
    overflow: hidden;
    font-size: 14.5px;
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .collection-card-meta {
    overflow: hidden;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .collection-card .collection-more {
    width: 40px;
    height: 40px;
    opacity: 0.6;
  }

  .collection-card:hover .collection-more,
  .collection-card .collection-more:focus-visible {
    opacity: 1;
  }

  .collections-toggle {
    display: inline-flex;
  }

  .folder-view {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0 clamp(16px, 2.4vw, 28px) 14px;
    padding: 14px 16px;
    border: 1px solid var(--line);
    border-radius: var(--r-l);
    background: var(--surface);
  }

  .folder-crumbs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    font-size: 12.5px;
    color: var(--ink-3);
  }

  .folder-crumb {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    padding: 4px 6px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-2);
    font-family: var(--f-ui);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  button.folder-crumb:hover {
    background: var(--sunken);
    color: var(--ink);
  }

  .folder-crumb.current {
    color: var(--accent);
    cursor: default;
  }

  .folder-sep {
    color: var(--ink-3);
    opacity: 0.7;
  }

  .folder-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .folder-head-text {
    min-width: 0;
  }

  .folder-title {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-size: 19px;
    font-weight: 800;
    letter-spacing: -0.01em;
  }

  .folder-title :global(svg) {
    flex: none;
    color: var(--accent);
  }

  .folder-title span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-sub {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--ink-3);
  }

  .folder-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  .folder-children {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .folder-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    max-width: 240px;
    min-height: 34px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 999px;
    background: var(--raised);
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) ease,
      background var(--dur-fast) ease;
  }

  .folder-chip:hover {
    border-color: var(--line-strong);
    background: var(--sunken);
  }

  .folder-chip :global(svg) {
    flex: none;
    color: var(--accent);
  }

  .folder-chip-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-chip-count {
    flex: none;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .detail-collections {
    margin-top: 18px;
  }

  .detail-collection-paths {
    margin: 4px 0 6px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--ink-2);
    overflow-wrap: anywhere;
  }

  .collection-action {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 0;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition: color var(--dur-fast) ease;
  }

  .collection-action:hover:not(:disabled) {
    color: var(--accent-strong);
  }

  .collection-action:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .share-action {
    display: flex;
    margin: 0 0 16px;
  }

  .collection-checks {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 46dvh;
    margin: 0 0 14px;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .collection-check {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 4px 8px 4px calc(8px + var(--depth, 0) * 16px);
    border-radius: var(--r-s);
    font-size: 13.5px;
    font-weight: 600;
    color: var(--ink);
    cursor: pointer;
  }

  .collection-check:hover {
    background: var(--sunken);
  }

  .collection-check input {
    flex: none;
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .collection-check :global(svg) {
    flex: none;
    color: var(--ink-3);
  }

  .collection-check.checked :global(svg) {
    color: var(--accent);
  }

  .collection-form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .collection-delete-note {
    margin: 0 0 16px;
    font-size: 13.5px;
    color: var(--ink-2);
  }

  /* ---------- Message bar ---------- */

  .messagebar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px clamp(16px, 2.4vw, 28px);
    border-top: 1px solid var(--line);
    background: var(--surface);
    color: var(--ink-2);
    font-size: 13px;
    line-height: 1.45;
  }

  .messagebar.error {
    color: var(--danger);
  }

  .message-text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .message-close {
    width: 28px;
    height: 28px;
  }

  .messagebar.selection-lift {
    margin-bottom: 68px;
  }

  /* ---------- Multi-select action bar ---------- */

  .selection-bar {
    position: fixed;
    left: 50%;
    bottom: 24px;
    z-index: 20;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 6px 8px;
    max-width: calc(100vw - 32px);
    padding: 8px 10px 8px 16px;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-l);
    background: var(--overlay);
    box-shadow: var(--shadow-3);
    font-family: var(--f-ui);
    transform: translateX(-50%);
    animation: selection-bar-in 180ms var(--ease-out);
  }

  @keyframes selection-bar-in {
    from {
      opacity: 0;
      transform: translate(-50%, 10px);
    }
    to {
      opacity: 1;
      transform: translate(-50%, 0);
    }
  }

  .selection-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .selection-count {
    font-size: 13px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    color: var(--ink);
    white-space: nowrap;
  }

  .selection-action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 36px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  .selection-action :global(svg) {
    flex: none;
  }

  .selection-action:hover:not(:disabled) {
    background: var(--sunken);
  }

  .selection-action:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .selection-action.danger {
    color: var(--danger);
  }

  .selection-action.danger:hover:not(:disabled) {
    background: var(--danger-soft);
  }

  .selection-cancel {
    width: 36px;
    height: 36px;
  }

  .selection-hint {
    flex-basis: 100%;
    padding: 0 4px 2px;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--ink-3);
    text-align: center;
  }

  /* ---------- FAB + bottom nav (mobile) ---------- */

  .fab {
    display: none;
    position: fixed;
    right: 18px;
    bottom: 84px;
    z-index: 10;
    align-items: center;
    justify-content: center;
    width: 54px;
    height: 54px;
    padding: 0;
    border: 0;
    border-radius: var(--r-l);
    background: var(--accent);
    color: var(--on-accent);
    cursor: pointer;
    box-shadow: var(--shadow-2);
    transition:
      transform var(--dur-fast) var(--ease-out),
      background var(--dur-fast) ease;
  }

  .fab:active:not(:disabled) {
    transform: scale(0.92);
  }

  .fab:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .bottom-nav {
    display: none;
  }

  /* ---------- Sheets & scrims ---------- */

  .scrim {
    position: fixed;
    inset: 0;
    z-index: 30;
    padding: 0;
    border: 0;
    background: color-mix(in srgb, var(--ink) 40%, transparent);
    cursor: default;
    animation: scrim-in 160ms ease;
  }

  /* Stacked confirm/create dialogs sit above the picker or sheet that opened them. */
  .scrim.top {
    z-index: 32;
  }

  .sheet.collection-dialog {
    z-index: 33;
  }

  @keyframes scrim-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .sheet {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: 31;
    width: min(440px, 92vw);
    max-height: 86dvh;
    overflow-y: auto;
    padding: 22px;
    border: 1px solid var(--line);
    border-radius: var(--r-l);
    background: var(--overlay);
    box-shadow: var(--shadow-3);
    transform: translate(-50%, -50%);
    animation: sheet-pop 200ms var(--ease-out);
  }

  @keyframes sheet-pop {
    from {
      opacity: 0;
      transform: translate(-50%, -48%) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translate(-50%, -50%) scale(1);
    }
  }

  .sheet-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 18px;
  }

  .sheet-head h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 800;
    letter-spacing: -0.01em;
  }

  .sheet-sub {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--ink-3);
  }

  .sheet-note {
    margin: 16px 0 0;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--ink-3);
  }

  .book-menu {
    position: fixed;
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 212px;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--overlay);
    box-shadow: var(--shadow-2);
    animation: menu-in 120ms var(--ease-out);
  }

  .menu-sep {
    height: 1px;
    margin: 4px 8px;
    background: var(--line);
  }

  .reader-menu .book-menu-item {
    min-height: 44px;
  }

  .book-menu.touch .book-menu-item {
    min-height: 46px;
  }

  .book-menu.touch {
    left: 50%;
    bottom: calc(20px + env(safe-area-inset-bottom, 0px));
    width: min(300px, calc(100vw - 32px));
    transform: translateX(-50%);
    box-shadow: var(--shadow-3);
    animation: menu-sheet-in 180ms var(--ease-out);
  }

  @keyframes menu-in {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @keyframes menu-sheet-in {
    from {
      opacity: 0;
      transform: translate(-50%, 12px);
    }
    to {
      opacity: 1;
      transform: translate(-50%, 0);
    }
  }

  .book-menu-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 42px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .book-menu-item :global(svg) {
    flex: none;
    color: var(--ink-2);
  }

  .book-menu-item span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .book-menu-item:hover,
  .book-menu-item:focus-visible {
    background: var(--sunken);
    outline: none;
  }

  .book-menu-item:focus-visible {
    box-shadow: inset 0 0 0 2px var(--focus);
  }

  .book-menu-item.danger,
  .book-menu-item.danger :global(svg) {
    color: var(--danger);
  }

  .book-menu-item:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .highlight-menu {
    position: fixed;
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 272px;
    padding: 12px 8px 6px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--overlay);
    box-shadow: var(--shadow-2);
    font-family: var(--f-ui);
    animation: menu-in 120ms var(--ease-out);
  }

  .highlight-menu.touch {
    left: 50%;
    bottom: calc(20px + env(safe-area-inset-bottom, 0px));
    width: min(340px, calc(100vw - 32px));
    transform: translateX(-50%);
    box-shadow: var(--shadow-3);
    animation: menu-sheet-in 180ms var(--ease-out);
  }

  .highlight-quote,
  .highlight-note {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    margin: 0 8px;
  }

  .highlight-quote {
    -webkit-line-clamp: 2;
    line-clamp: 2;
    font-family: var(--f-book);
    font-size: 13.5px;
    line-height: 1.45;
    color: var(--ink);
  }

  .highlight-note {
    margin-top: 3px;
    margin-bottom: 6px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--ink-2);
  }

  .highlight-menu .highlight-quote + .book-menu-item {
    margin-top: 8px;
  }

  .highlight-menu .book-menu-item {
    min-height: 44px;
  }

  .book-sheet-head {
    display: flex;
    align-items: flex-start;
    gap: 16px;
    margin-bottom: 18px;
  }

  .book-sheet-cover {
    position: relative;
    flex: none;
    width: 84px;
    aspect-ratio: 2 / 3;
    border-radius: var(--r-s);
    overflow: hidden;
    background: var(--sunken);
    box-shadow: var(--cover-shadow);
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
    font-size: 12.5px;
    color: var(--ink-3);
  }

  .book-sheet .read-button {
    margin: 0 0 18px;
  }

  .book-sheet-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0 18px;
    margin: -4px 0 14px;
  }

  .book-sheet-error {
    margin: 0 0 14px;
  }

  /* ---------- Sync ---------- */

  .sync-form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--ink-2);
  }

  .field input {
    height: 42px;
    padding: 0 13px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--raised);
    color: var(--ink);
    font-size: 14px;
    font-weight: 400;
    transition:
      border-color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .field input:focus-visible {
    border-color: var(--accent);
    outline: none;
    box-shadow: 0 0 0 3px var(--focus);
  }

  .sync-facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0 0 18px;
  }

  .sync-facts div {
    display: grid;
    grid-template-columns: 84px minmax(0, 1fr);
    gap: 10px;
    align-items: baseline;
  }

  .sync-facts dt {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .sync-facts dd {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .sync-facts dd.mono {
    font-family: var(--f-mono);
    font-size: 12px;
    color: var(--ink-2);
  }

  .sync-hint {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--ink-3);
  }

  .sync-hint code {
    font-family: var(--f-mono);
    font-size: 11.5px;
    color: var(--ink-2);
  }

  .sync-error,
  .sync-message {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
  }

  .sync-error {
    color: var(--danger);
  }

  .sync-message {
    color: var(--success);
  }

  .sync-actions {
    display: flex;
    gap: 10px;
    margin-top: 4px;
  }

  /* ---------- Reader ---------- */

  .reader {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
    background: var(--canvas);
  }

  .reader-bar {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    padding: 10px clamp(14px, 2.4vw, 24px);
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    transition:
      transform 260ms var(--ease-spring),
      opacity 200ms ease;
  }

  .reader-title {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .reader-name {
    overflow: hidden;
    font-size: 14.5px;
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .reader-meta {
    font-size: 11.5px;
    color: var(--ink-3);
  }

  .reader-percent {
    flex: none;
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .page-controls,
  .zoom-controls {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
  }

  .page-count {
    min-width: 64px;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    text-align: center;
    color: var(--ink-2);
  }

  .zoom-value {
    min-width: 70px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    text-align: center;
    white-space: nowrap;
    color: var(--ink-3);
  }

  .reader-stage {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  /* Paged reading owns horizontal drags via pointer events; vertical pan stays native. */
  .reader-stage.paged-stage,
  .reader-scroll.paged {
    touch-action: pan-y;
  }

  .reader-scroll {
    flex: 1;
    min-height: 0;
    padding: clamp(24px, 5vh, 56px) clamp(20px, 4vw, 48px) 96px;
    overflow-y: auto;
  }

  .epub-host {
    flex: 1;
    min-height: 0;
    padding: 10px clamp(16px, 3vw, 36px) 8px;
  }

  .epub-transition {
    position: absolute;
    inset: 0;
    z-index: 4;
    display: flex;
    flex-direction: column;
    padding: clamp(64px, 19vh, 176px) clamp(24px, 6vw, 56px) 24px;
    overflow-y: auto;
    background: var(--canvas);
    color: var(--ink);
    font-family: var(--f-ui);
    cursor: pointer;
    outline: none;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    animation: epub-transition-in 180ms var(--ease-out);
  }

  @keyframes epub-transition-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }

    to {
      opacity: 1;
      transform: none;
    }
  }

  .epub-transition-inner {
    display: flex;
    flex-direction: column;
    gap: clamp(22px, 4vh, 36px);
    width: 100%;
    max-width: 520px;
  }

  .epub-transition-section {
    min-width: 0;
  }

  .epub-transition-label {
    margin: 0 0 8px;
    font-size: 13px;
    font-weight: 600;
    line-height: 1.3;
    color: var(--ink-2);
  }

  .epub-transition-row {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }

  .epub-transition-check {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    margin-top: 4px;
    border-radius: var(--r-pill);
    background: var(--accent);
    color: var(--on-accent);
  }

  .epub-transition-title {
    min-width: 0;
    max-height: 2.5em;
    overflow: hidden;
    font-size: 24px;
    font-weight: 700;
    line-height: 1.25;
    color: var(--ink);
    overflow-wrap: anywhere;
  }

  .epub-transition-source {
    margin: 6px 0 0 34px;
    overflow: hidden;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--ink-3);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .epub-transition-foot {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    margin-top: auto;
    padding-top: 24px;
    text-align: center;
    pointer-events: none;
  }

  .epub-transition-hint {
    font-size: 12px;
    color: var(--ink-3);
  }

  .epub-transition-count {
    font-family: var(--f-mono);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-2);
  }

  .reader-overlay {
    position: absolute;
    top: 38%;
    left: 50%;
    margin: 0;
    padding: 10px 16px;
    border-radius: var(--r-m);
    background: color-mix(in srgb, var(--surface) 92%, transparent);
    box-shadow: var(--shadow-1);
    font-size: 13px;
    color: var(--ink-2);
    transform: translate(-50%, -50%);
  }

  .reader-overlay.error {
    color: var(--danger);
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
    top: 58px;
    right: clamp(14px, 2.4vw, 24px);
    z-index: 6;
    width: 264px;
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: var(--r-l);
    background: var(--overlay);
    box-shadow: var(--shadow-3);
    animation: sheet-pop 180ms var(--ease-out);
  }

  .option-row {
    display: flex;
    flex-direction: column;
    gap: 7px;
    margin-bottom: 16px;
  }

  .option-row:last-child {
    margin-bottom: 0;
  }

  .option-label {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .option-hint {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--ink-2);
  }

  .option-group {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: var(--r-m);
    background: var(--sunken);
  }

  .option-group button {
    flex: 1;
    height: 34px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-2);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease,
      box-shadow var(--dur-fast) ease;
  }

  .option-group button:hover:not(:disabled):not(.active) {
    color: var(--ink);
  }

  .option-group button.active {
    background: var(--raised);
    color: var(--ink);
    box-shadow: var(--shadow-1);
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
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    text-align: center;
    color: var(--ink-2);
  }

  /* ---------- Bookmarks ---------- */

  .bookmarks-trigger {
    flex: none;
  }

  .bookmark-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 8px 18px;
    border-bottom: 1px solid var(--line);
  }

  .bookmark-jump {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: center;
    gap: 3px;
    min-width: 0;
    min-height: 44px;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }

  .bookmark-jump:hover .bookmark-label {
    color: var(--accent);
  }

  .bookmark-label {
    font-size: 13.5px;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .bookmark-meta {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .bookmark-delete {
    color: var(--ink-3);
  }

  .bookmark-delete:hover:not(:disabled) {
    color: var(--danger);
  }

  .bookmark-retry {
    margin: -4px 18px 16px;
  }

  .reader-toast {
    position: absolute;
    bottom: 24px;
    left: 50%;
    z-index: 6;
    max-width: min(360px, calc(100vw - 32px));
    margin: 0;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--overlay);
    box-shadow: var(--shadow-2);
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--danger);
    transform: translateX(-50%);
  }

  .dock-bookmarks {
    position: relative;
  }

  .dock-bookmarks .count-badge {
    position: absolute;
    top: 2px;
    right: 0;
    min-width: 15px;
    height: 15px;
    font-size: 9.5px;
  }

  /* ---------- Contents ---------- */

  .navigation-trigger {
    flex: none;
  }

  .nav-jump {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: 6px 10px;
    padding: 10px 18px;
    border-bottom: 1px solid var(--line);
  }

  .nav-jump-form {
    display: flex;
    flex: 1 1 128px;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .nav-jump-label {
    flex: none;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .nav-jump-input {
    flex: 1;
    width: 100%;
    min-width: 0;
    height: 34px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: var(--r-s);
    background: var(--raised);
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .nav-jump-input:focus-visible {
    border-color: var(--accent);
    outline: none;
    box-shadow: 0 0 0 3px var(--focus);
  }

  .nav-jump-go {
    flex: none;
    height: 34px;
    padding: 0 11px;
    border: 1px solid var(--line);
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--dur-fast) ease;
  }

  .nav-jump-go:hover:not(:disabled) {
    background: color-mix(in srgb, var(--ink) 6%, transparent);
  }

  .nav-jump-go:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .nav-loading {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    padding: 18px;
    font-size: 13px;
    color: var(--ink-2);
  }

  .nav-spinner {
    flex: none;
    width: 16px;
    height: 16px;
    border: 2px solid var(--line-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: nav-spin 700ms linear infinite;
  }

  @keyframes nav-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .nav-list {
    padding: 4px 0;
  }

  .nav-row {
    display: flex;
    align-items: flex-start;
    gap: 2px;
    padding: 0 10px 0 calc(6px + var(--nav-depth, 0) * 14px);
    border-bottom: 1px solid var(--line);
  }

  .nav-row.active {
    background: var(--accent-soft);
  }

  .nav-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 30px;
    min-height: 44px;
    padding: 0;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
  }

  .nav-toggle:hover {
    color: var(--ink);
    background: color-mix(in srgb, var(--ink) 7%, transparent);
  }

  .nav-toggle-spacer {
    flex: none;
    width: 30px;
  }

  .nav-item-button {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    min-height: 44px;
    padding: 10px 4px;
    border: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13.5px;
    font-weight: 500;
    line-height: 1.4;
    text-align: left;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .nav-item-button:hover:not(:disabled) {
    color: var(--accent);
  }

  .nav-item-button.active {
    color: var(--accent);
    font-weight: 700;
  }

  .nav-item-button.group-label {
    font-weight: 700;
  }

  .nav-item-button.disabled {
    color: var(--ink-3);
    cursor: default;
  }

  /* ---------- In-book search ---------- */

  .reader-search-trigger {
    flex: none;
  }

  .reader-search-form {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    margin: 12px 18px 10px;
    padding: 0 3px 0 10px;
    border: 1px solid var(--line);
    border-radius: var(--r-s);
    background: var(--raised);
  }

  .reader-search-form:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--focus);
  }

  .reader-search-icon {
    display: inline-flex;
    flex: none;
    color: var(--ink-3);
  }

  .reader-search-input {
    flex: 1;
    min-width: 0;
    height: 38px;
    padding: 0 4px;
    border: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 14px;
    outline: none;
    appearance: none;
  }

  .reader-search-input::-webkit-search-cancel-button {
    display: none;
  }

  .reader-search-input::placeholder {
    color: var(--ink-3);
  }

  .reader-search-status {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    padding: 10px 18px;
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--ink-2);
  }

  .reader-search-status-text {
    flex: 1;
    min-width: 0;
  }

  .reader-search-cancel {
    flex: none;
  }

  .reader-search-note {
    flex: none;
    margin: 0;
    padding: 8px 18px;
    border-bottom: 1px solid var(--line);
    font-size: 12px;
    line-height: 1.45;
    color: var(--ink-3);
  }

  .reader-search-list {
    padding: 4px 0;
  }

  .reader-search-row {
    border-bottom: 1px solid var(--line);
  }

  .reader-search-result {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    width: 100%;
    min-height: 44px;
    padding: 10px 18px;
    border: 0;
    background: transparent;
    color: var(--ink);
    font-family: var(--f-ui);
    text-align: left;
    cursor: pointer;
  }

  .reader-search-result:hover,
  .reader-search-result.selected {
    background: var(--accent-soft);
  }

  .reader-search-label {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.02em;
    color: var(--ink-3);
  }

  .reader-search-excerpt {
    font-size: 13px;
    line-height: 1.5;
    color: var(--ink-2);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .reader-search-excerpt mark {
    padding: 0 1px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--highlight) 55%, transparent);
    color: var(--ink);
    font-weight: 700;
  }

  /* ---------- Notes ---------- */

  .notes-scrim {
    display: none;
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
    border-left: 1px solid var(--line);
    background: var(--surface);
    box-shadow: var(--shadow-3);
    animation: notes-in 220ms var(--ease-spring);
  }

  @keyframes notes-in {
    from {
      opacity: 0;
      transform: translateX(20px);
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
    font-size: 15px;
    font-weight: 800;
  }

  .notes-sub {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--ink-3);
  }

  .notes-empty {
    margin: 0;
    padding: 18px;
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--ink-2);
  }

  .notes-empty strong {
    color: var(--ink);
    font-weight: 700;
  }

  .notes-error {
    flex: none;
    margin: 0;
    padding: 10px 18px;
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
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
    border-left: 3px solid var(--highlight);
    background: transparent;
    color: var(--ink);
    font-family: var(--f-book);
    font-size: 13.5px;
    line-height: 1.55;
    text-align: left;
    cursor: pointer;
    transition: border-color var(--dur-fast) ease;
  }

  .note-jump:hover {
    border-left-color: var(--accent);
  }

  .note-quote {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    -webkit-user-select: text;
    user-select: text;
    -webkit-touch-callout: default;
  }

  .note-input {
    width: 100%;
    min-height: 56px;
    padding: 9px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-s);
    background: var(--raised);
    color: var(--ink);
    font-family: var(--f-ui);
    font-size: 13px;
    line-height: 1.5;
    resize: vertical;
  }

  .note-input::placeholder {
    color: var(--ink-3);
  }

  .note-input:focus-visible {
    border-color: var(--accent);
    outline: none;
    box-shadow: 0 0 0 3px var(--focus);
  }

  .note-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .note-meta {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--ink-3);
  }

  .note-delete {
    padding: 4px 0;
    border: 0;
    background: transparent;
    color: var(--ink-3);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: color var(--dur-fast) ease;
  }

  .note-delete:hover {
    color: var(--danger);
  }

  /* ---------- Selection toolbar ---------- */

  .selection-toolbar {
    position: fixed;
    z-index: 20;
    display: flex;
    gap: 2px;
    padding: 4px;
    border-radius: var(--r-m);
    background: var(--ink);
    box-shadow: var(--shadow-3);
    transform: translate(-50%, -50%);
    animation: sheet-pop 140ms var(--ease-out);
  }

  .selection-toolbar button {
    display: inline-flex;
    align-items: center;
    height: 34px;
    padding: 0 14px;
    border: 0;
    border-radius: var(--r-s);
    background: transparent;
    color: var(--canvas);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--dur-fast) ease;
  }

  .selection-toolbar button:hover:not(:disabled) {
    background: color-mix(in srgb, var(--canvas) 18%, transparent);
  }

  .selection-toolbar button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  /* ---------- PDF & prose ---------- */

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
    border-radius: 4px;
    background: var(--raised);
    box-shadow: var(--cover-shadow);
  }

  .pdf-scroll :global(.pdf-page-shell canvas) {
    display: block;
    width: 100%;
    height: 100%;
    background: #fff;
  }

  .prose {
    max-width: 680px;
    margin: 0 auto;
    font-family: var(--f-book);
    font-size: 18px;
    line-height: 1.75;
    overflow-wrap: break-word;
  }

  .prose :global(:is(h1, h2, h3, h4, h5, h6)) {
    scroll-margin-top: 24px;
  }

  .prose :global(h1) {
    margin: 0 0 24px;
    font-family: var(--f-ui);
    font-weight: 800;
    font-size: clamp(30px, 4vw, 40px);
    line-height: 1.15;
    letter-spacing: -0.02em;
  }

  .prose :global(h2) {
    margin: 40px 0 12px;
    font-family: var(--f-ui);
    font-size: 23px;
    font-weight: 700;
    line-height: 1.3;
    letter-spacing: -0.01em;
  }

  .prose :global(h3) {
    margin: 28px 0 8px;
    font-family: var(--f-ui);
    font-size: 18px;
    font-weight: 700;
  }

  .prose :global(p) {
    margin: 0 0 1.1em;
  }

  .prose :global(a) {
    color: var(--accent);
    text-underline-offset: 3px;
  }

  .prose :global(strong) {
    font-weight: 700;
  }

  .prose :global(code) {
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--sunken);
    font-family: var(--f-mono);
    font-size: 0.82em;
  }

  .prose :global(pre) {
    margin: 1.4em 0;
    padding: 14px 16px;
    overflow-x: auto;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--surface);
    font-family: var(--f-mono);
    font-size: 12.5px;
    line-height: 1.6;
  }

  .prose :global(pre code) {
    padding: 0;
    background: none;
    font-size: inherit;
  }

  .prose :global(blockquote) {
    margin: 1.4em 0;
    padding: 2px 0 2px 18px;
    border-left: 3px solid var(--accent);
    color: var(--ink-2);
    font-style: italic;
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
    border-top: 1px solid var(--line-strong);
  }

  .prose :global(table) {
    width: 100%;
    margin: 1.4em 0;
    border-collapse: collapse;
    font-family: var(--f-ui);
    font-size: 14px;
  }

  .prose :global(th),
  .prose :global(td) {
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }

  .prose :global(th) {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .prose :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: var(--r-s);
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

  .editor-wrap {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 920px;
    margin: 0 auto;
  }

  .editor-error {
    margin: 0;
    font-size: 13px;
    color: var(--danger);
  }

  .md-editor {
    width: 100%;
    min-height: calc(100dvh - 210px);
    padding: 18px 20px;
    border: 1px solid var(--line);
    border-radius: var(--r-m);
    background: var(--surface);
    color: var(--ink);
    font-family: var(--f-mono);
    font-size: 13px;
    line-height: 1.7;
    resize: vertical;
    tab-size: 2;
  }

  .md-editor:focus-visible {
    border-color: var(--accent);
    outline: none;
    box-shadow: 0 0 0 3px var(--focus);
  }

  /* ---------- Progress & scrubber ---------- */

  .reader-progress {
    position: relative;
    flex: none;
    height: 3px;
    background: color-mix(in srgb, var(--ink) 10%, transparent);
  }

  .reader-progress > span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 140ms linear;
  }

  .progress-scrub {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 20px;
    display: flex;
    align-items: flex-end;
    opacity: 0;
    transition: opacity var(--dur-fast) ease;
  }

  .reader-progress:hover .progress-scrub,
  .reader-progress:focus-within .progress-scrub {
    opacity: 1;
  }

  .scrubber {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 20px;
    margin: 0;
    background: transparent;
    cursor: pointer;
  }

  .scrubber::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--ink) 16%, transparent);
  }

  .scrubber::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 14px;
    height: 14px;
    margin-top: -5px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: var(--shadow-1);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .scrubber:hover::-webkit-slider-thumb,
  .scrubber:active::-webkit-slider-thumb {
    transform: scale(1.2);
  }

  .scrubber::-moz-range-track {
    height: 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--ink) 16%, transparent);
  }

  .scrubber::-moz-range-thumb {
    width: 14px;
    height: 14px;
    border: 0;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: var(--shadow-1);
  }

  .scrubber:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .reader-dock {
    display: none;
  }

  /* ---------- Responsive ---------- */

  @media (max-width: 1040px) {
    .overview {
      display: none;
    }

    .search input {
      width: 130px;
    }

    .hero-queue {
      display: none;
    }
  }

  @media (max-width: 820px) {
    .columns,
    .row {
      grid-template-columns: minmax(0, 1fr) 90px;
    }

    .columns span:nth-child(3),
    .columns span:nth-child(4),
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

    .selection-bar {
      right: 12px;
      left: 12px;
      bottom: calc(76px + env(safe-area-inset-bottom, 0px));
      max-width: none;
      padding: 10px 12px;
      transform: none;
      animation: none;
    }

    .selection-count {
      flex: 1;
    }

    .selection-cancel {
      order: 2;
    }

    .selection-actions {
      flex-basis: 100%;
      order: 3;
      gap: 8px;
    }

    .selection-actions .selection-action {
      flex: 1;
    }

    .selection-hint {
      order: 4;
    }

    .messagebar.selection-lift {
      margin-bottom: 150px;
    }

    .topbar {
      padding: 14px 16px 8px;
    }

    .view-title {
      font-size: 22px;
    }

    .controls {
      gap: 4px;
    }

    .search {
      display: none;
    }

    .search.open {
      display: flex;
      position: absolute;
      top: 10px;
      left: 16px;
      right: 16px;
      z-index: 5;
      box-shadow: var(--shadow-2);
    }

    .search.open input {
      width: 100%;
    }

    .search-toggle {
      display: inline-flex;
    }

    .sort {
      display: none;
    }

    .folder-view {
      margin: 0 16px 12px;
      padding: 12px 14px;
    }

    .folder-title {
      font-size: 17px;
    }

    .folder-actions .button {
      height: 40px;
    }

    .import-button {
      display: none;
    }

    .filter-row {
      display: flex;
    }

    .gallery {
      grid-template-columns: repeat(3, 1fr);
      gap: 20px 12px;
    }

    .gallery-pane {
      padding: 4px 16px 120px;
    }

    .collections-page {
      padding: 4px 16px 120px;
    }

    .list-pane {
      padding: 0 16px 120px;
    }

    .tile-meta {
      display: none;
    }

    .tile-title {
      font-size: 12.5px;
    }

    .row {
      min-height: 52px;
    }

    .continue-hero {
      gap: 16px;
      padding: 16px;
    }

    .hero-cover-wrap {
      width: 84px;
    }

    .hero-title {
      font-size: 19px;
    }

    .empty-art {
      height: 100px;
    }

    .empty-book {
      width: 54px;
    }

    .empty-book.b1 {
      height: 80px;
    }

    .empty-book.b2 {
      height: 98px;
    }

    .empty-book.b3 {
      height: 74px;
    }

    .fab {
      display: flex;
    }

    .bottom-nav {
      display: flex;
      flex: none;
      align-items: stretch;
      justify-content: space-around;
      padding: 6px 8px 10px;
      border-top: 1px solid var(--line);
      background: var(--surface);
    }

    .bottom-item {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 3px;
      flex: 1;
      padding: 6px 0;
      border: 0;
      border-radius: var(--r-m);
      background: transparent;
      color: var(--ink-3);
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
      transition: color var(--dur-fast) ease;
    }

    .bottom-item.active {
      color: var(--accent);
    }

    .sheet {
      top: auto;
      right: 0;
      bottom: 0;
      left: 0;
      width: 100%;
      max-height: 82dvh;
      border: 0;
      border-top: 1px solid var(--line);
      border-radius: var(--r-sheet) var(--r-sheet) 0 0;
      transform: none;
      animation: sheet-up 260ms var(--ease-spring);
    }

    .sheet::before {
      content: "";
      display: block;
      width: 36px;
      height: 4px;
      margin: 0 auto 14px;
      border-radius: 4px;
      background: var(--line-strong);
    }

    @keyframes sheet-up {
      from {
        opacity: 0;
        transform: translateY(28px);
      }
      to {
        opacity: 1;
        transform: none;
      }
    }

    .settings-scrim {
      background: color-mix(in srgb, var(--ink) 40%, transparent);
    }

    .notes-scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 3;
      padding: 0;
      border: 0;
      background: color-mix(in srgb, var(--ink) 40%, transparent);
      cursor: default;
      animation: scrim-in 160ms ease;
    }

    /* Reader: single-row chrome, auto-hide, bottom dock */
    .reader-bar {
      position: absolute;
      top: 0;
      left: 0;
      right: 0;
      z-index: 7;
      gap: 6px;
      padding: 8px 10px;
      box-shadow: var(--shadow-1);
    }

    .reader-meta,
    .reader-percent,
    .page-controls,
    .zoom-controls,
    .bookmarks-trigger,
    .navigation-trigger,
    .reader-search-trigger,
    .notes-trigger-label,
    .edit-trigger-label {
      display: none;
    }

    .reader-toast {
      bottom: 88px;
    }

    .reader-name {
      font-size: 13.5px;
    }

    .reader-dock {
      position: absolute;
      left: 0;
      right: 0;
      bottom: 3px;
      z-index: 7;
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 8px 12px;
      background: var(--surface);
      border-top: 1px solid var(--line);
      box-shadow: var(--shadow-1);
      transition:
        transform 260ms var(--ease-spring),
        opacity 200ms ease;
    }

    .dock-track {
      display: flex;
      flex: 1;
      flex-direction: column;
      gap: 2px;
      min-width: 0;
    }

    .dock-count {
      font-size: 11px;
      font-variant-numeric: tabular-nums;
      text-align: center;
      color: var(--ink-3);
    }

    .reader-progress {
      position: absolute;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 8;
    }

    .progress-scrub {
      display: none;
    }

    .chrome-hidden .reader-bar {
      transform: translateY(-110%);
      opacity: 0;
      pointer-events: none;
    }

    .chrome-hidden .reader-dock {
      transform: translateY(110%);
      opacity: 0;
      pointer-events: none;
    }

    .epub-transition {
      padding: clamp(72px, 18vh, 150px) 24px calc(80px + env(safe-area-inset-bottom, 0px));
    }

    .epub-transition-title {
      font-size: 21px;
    }

    .notes-panel {
      position: fixed;
      top: auto;
      right: 0;
      bottom: 0;
      left: 0;
      width: 100%;
      max-height: 82dvh;
      border-left: 0;
      border-top: 1px solid var(--line);
      border-radius: var(--r-sheet) var(--r-sheet) 0 0;
      animation: sheet-up 260ms var(--ease-spring);
    }

    .settings-panel {
      position: fixed;
      top: auto;
      right: 0;
      bottom: 0;
      left: 0;
      width: 100%;
      max-height: 82dvh;
      overflow-y: auto;
      border: 0;
      border-top: 1px solid var(--line);
      border-radius: var(--r-sheet) var(--r-sheet) 0 0;
      animation: sheet-up 260ms var(--ease-spring);
    }

    .settings-panel::before {
      content: "";
      display: block;
      width: 36px;
      height: 4px;
      margin: 0 auto 14px;
      border-radius: 4px;
      background: var(--line-strong);
    }

    .navigation-panel::before,
    .reader-search-panel::before {
      content: "";
      flex: none;
      display: block;
      width: 36px;
      height: 4px;
      margin: 10px auto 0;
      border-radius: 4px;
      background: var(--line-strong);
    }
  }

  @media (pointer: coarse) {
    .icon-button {
      width: 44px;
      height: 44px;
    }

    .selection-action {
      height: 44px;
      padding: 0 12px;
    }

    .selection-cancel {
      width: 44px;
      height: 44px;
    }

    .download-badge,
    .queue-wrap .download-badge,
    .rows > li > .download-badge {
      width: 44px;
      height: 44px;
    }

    .queue-card.has-download {
      padding-right: 60px;
    }

    .row.has-download {
      padding-right: 62px;
    }

    .book-menu-item {
      min-height: 44px;
    }

    .nav-jump-input,
    .nav-jump-go {
      min-height: 44px;
    }

    .nav-toggle,
    .nav-toggle-spacer {
      width: 44px;
    }

    .folder-chip {
      min-height: 44px;
    }

    .folder-crumb {
      min-height: 40px;
    }

    .icon-button.subtle {
      width: 40px;
      height: 40px;
    }

    .reader-search-input,
    .reader-search-result {
      min-height: 44px;
    }

    .reader-search-form .reader-search-clear {
      width: 44px;
      height: 44px;
    }

    .text-button,
    .button {
      height: 44px;
    }

    .button.large {
      height: 50px;
    }

    .nav-item {
      min-height: 44px;
    }

    .collection-row,
    .collection-select {
      min-height: 44px;
    }

    .collection-toggle {
      width: 30px;
      height: 44px;
    }

    .collection-more {
      width: 40px;
      height: 40px;
    }

    .collection-action {
      display: inline-flex;
      align-items: center;
      min-height: 44px;
    }

    .rail-item {
      width: 44px;
      height: 44px;
    }

    .view-button {
      width: 40px;
      height: 40px;
    }

    .option-group button {
      height: 44px;
    }

    .theme-seg button {
      height: 40px;
    }

    .chip {
      height: 40px;
    }

    .search,
    .sort {
      height: 44px;
    }

    .field input {
      height: 48px;
    }

    .selection-toolbar button {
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

    .bottom-item {
      min-height: 48px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress span {
      width: 100%;
      animation: none;
      opacity: 0.5;
    }

    .skeleton,
    .skeleton-line,
    .tile-cover img,
    .hero-cover img,
    .queue-cover img,
    .detail-cover img,
    .book-sheet-cover img {
      animation: none;
    }

    .nav-spinner {
      animation: none;
    }

    .epub-transition {
      animation: none;
    }
  }

  @media (max-height: 560px) {
    .epub-transition {
      padding-top: 48px;
    }

    .epub-transition-inner {
      gap: 16px;
    }

    .epub-transition-title {
      font-size: 20px;
    }
  }
</style>
