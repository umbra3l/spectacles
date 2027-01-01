/**
 * Pure helpers for the reader navigation sheet: EPUB TOC flattening, PDF
 * outline destination resolution, percent/page math and paged-text column math.
 */

export interface EpubTocItem {
  label?: unknown;
  href?: unknown;
  id?: unknown;
  subitems?: readonly EpubTocItem[] | null;
}

export interface EpubTocRow {
  kind: "epub";
  key: string;
  label: string;
  depth: number;
  parentKey: string | null;
  hasChildren: boolean;
  href: string | null;
  epubId: number | null;
}

export interface PdfOutlineNode {
  title?: unknown;
  dest?: unknown;
  url?: unknown;
  items?: readonly PdfOutlineNode[] | null;
}

export interface PdfOutlineRow {
  kind: "pdf";
  key: string;
  label: string;
  depth: number;
  parentKey: string | null;
  hasChildren: boolean;
  /** True only for rows with an internal destination; external `url` rows stay inert. */
  navigable: boolean;
}

export interface HeadingRow {
  kind: "heading";
  key: string;
  label: string;
  depth: number;
  parentKey: string | null;
  hasChildren: boolean;
  /** Index into the heading element table captured when the sheet opened. */
  index: number;
}

export type NavigationRow = EpubTocRow | PdfOutlineRow | HeadingRow;

function cleanLabel(value: unknown): string {
  return typeof value === "string" && value.trim() ? value.trim() : "Untitled";
}

/** Depth-first flatten of a foliate book TOC (`subitems` nesting) into renderable rows. */
export function flattenEpubToc(toc: readonly EpubTocItem[] | null | undefined): EpubTocRow[] {
  const rows: EpubTocRow[] = [];
  const walk = (items: readonly EpubTocItem[] | null | undefined, parentKey: string | null, depth: number) => {
    if (!Array.isArray(items)) return;
    items.forEach((item, index) => {
      if (!item || typeof item !== "object") return;
      const key = parentKey === null ? String(index) : `${parentKey}.${index}`;
      const subitems = Array.isArray(item.subitems) ? item.subitems : [];
      rows.push({
        kind: "epub",
        key,
        label: cleanLabel(item.label),
        depth,
        parentKey,
        hasChildren: subitems.length > 0,
        href: typeof item.href === "string" && item.href.trim() ? item.href.trim() : null,
        epubId: typeof item.id === "number" && Number.isFinite(item.id) ? item.id : null,
      });
      if (subitems.length > 0) walk(subitems, key, depth + 1);
    });
  };
  walk(toc, null, 0);
  return rows;
}

export interface EpubTocNeighbors {
  current: EpubTocRow | null;
  prev: EpubTocRow | null;
  next: EpubTocRow | null;
}

export interface EpubSpineSection {
  id?: string | null;
  linear?: string | null;
}

/** Nearest linear spine section in `dir`, skipping `linear="no"` like foliate's paginator. */
export function adjacentLinearSection(
  sections: readonly EpubSpineSection[],
  index: number,
  dir: 1 | -1,
): number | null {
  if (!Number.isFinite(index)) return null;
  for (let i = index + dir; i >= 0 && i < sections.length; i += dir) {
    if (sections[i]?.linear !== "no") return i;
  }
  return null;
}

function normalizeEpubHref(href: string | null | undefined): string {
  if (!href) return "";
  let path = href.split("#")[0] ?? "";
  try {
    path = decodeURI(path);
  } catch {
    // keep the raw path when it is not valid percent-encoding
  }
  return path.replace(/^\.?\//, "");
}

/**
 * Readable label for a spine section: the first TOC row pointing at it, then
 * the caller's TOC-neighbor hint, then `Chapter N` by linear position.
 */
export function epubSectionLabel(
  rows: readonly EpubTocRow[],
  sections: readonly EpubSpineSection[],
  index: number,
  hint?: EpubTocRow | null,
): string {
  const path = normalizeEpubHref(sections[index]?.id);
  const match = path
    ? rows.find((row) => normalizeEpubHref(row.href) === path)
    : undefined;
  if (match) return match.label;
  if (hint?.label) return hint.label;
  let chapter = 0;
  for (let i = 0; i <= index && i < sections.length; i++) {
    if (sections[i]?.linear !== "no") chapter++;
  }
  return chapter > 0 ? `Chapter ${chapter}` : `Section ${index + 1}`;
}

/**
 * Prev/current/next chapter rows around the active TOC entry in flat TOC order.
 * Falls back to the first row while no active entry is known yet.
 */
export function tocNeighbors(
  rows: readonly EpubTocRow[],
  activeId: number | null | undefined,
): EpubTocNeighbors {
  if (rows.length === 0) return { current: null, prev: null, next: null };
  const match =
    typeof activeId === "number" && Number.isFinite(activeId)
      ? rows.findIndex((row) => row.epubId === activeId)
      : -1;
  const index = match >= 0 ? match : 0;
  return {
    current: rows[index] ?? null,
    prev: index > 0 ? (rows[index - 1] ?? null) : null,
    next: index < rows.length - 1 ? (rows[index + 1] ?? null) : null,
  };
}

/**
 * Flatten a pdf.js outline. Raw destinations stay in a plain Map so pdf.js
 * objects never enter reactive state; `url` rows are never internal targets.
 */
export function flattenPdfOutline(outline: readonly PdfOutlineNode[] | null | undefined): {
  rows: PdfOutlineRow[];
  destinations: Map<string, unknown>;
} {
  const rows: PdfOutlineRow[] = [];
  const destinations = new Map<string, unknown>();
  const walk = (items: readonly PdfOutlineNode[] | null | undefined, parentKey: string | null, depth: number) => {
    if (!Array.isArray(items)) return;
    items.forEach((item, index) => {
      if (!item || typeof item !== "object") return;
      const key = parentKey === null ? String(index) : `${parentKey}.${index}`;
      const subitems = Array.isArray(item.items) ? item.items : [];
      const dest = item.dest;
      const navigable = typeof dest === "string" || Array.isArray(dest);
      rows.push({
        kind: "pdf",
        key,
        label: cleanLabel(item.title),
        depth,
        parentKey,
        hasChildren: subitems.length > 0,
        navigable,
      });
      if (navigable) destinations.set(key, dest);
      if (subitems.length > 0) walk(subitems, key, depth + 1);
    });
  };
  walk(outline, null, 0);
  return { rows, destinations };
}

/** Keys of every ancestor of `activeKey`, root first. */
export function activeAncestors(
  rows: readonly { key: string; parentKey: string | null }[],
  activeKey: string,
): string[] {
  const byKey = new Map(rows.map((row) => [row.key, row]));
  const ancestors: string[] = [];
  const seen = new Set<string>();
  let current = byKey.get(activeKey)?.parentKey ?? null;
  while (current !== null && !seen.has(current)) {
    seen.add(current);
    ancestors.push(current);
    current = byKey.get(current)?.parentKey ?? null;
  }
  return ancestors.reverse();
}

/** Clamp a 1-based page target into 1..totalPages. */
export function clampPage(page: number, totalPages: number): number {
  const total = Number.isFinite(totalPages) ? Math.max(1, Math.floor(totalPages)) : 1;
  if (!Number.isFinite(page)) return 1;
  return Math.min(total, Math.max(1, Math.round(page)));
}

/** 0→1, 1→total, rounding and clamping like progress restore. */
export function percentToPage(ratio: number, totalPages: number): number {
  const total = Number.isFinite(totalPages) ? Math.max(1, Math.floor(totalPages)) : 1;
  const safe = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  return clampPage(Math.round(safe * total), total);
}

export interface PdfDestinationDocument {
  getDestination(name: string): Promise<unknown> | unknown;
  getPageIndex(ref: unknown): Promise<number> | number;
}

/**
 * Resolve a pdf.js outline destination to a 1-based document page, matching the
 * viewer's link service: named destinations via getDestination, explicit arrays
 * taken as-is, `{ num }` refs via getPageIndex, bare integers as zero-based
 * page indices. Malformed or out-of-range destinations yield null.
 */
export async function resolvePdfDestination(
  doc: PdfDestinationDocument,
  dest: unknown,
  totalPages: number,
): Promise<number | null> {
  if (dest === null || dest === undefined) return null;
  let explicit: unknown = dest;
  if (typeof dest === "string") {
    try {
      explicit = await doc.getDestination(dest);
    } catch {
      return null;
    }
  }
  if (!Array.isArray(explicit) || explicit.length === 0) return null;
  const ref: unknown = explicit[0];
  let page: number | null = null;
  if (typeof ref === "number") {
    if (Number.isInteger(ref) && ref >= 0) page = ref + 1;
  } else if (ref !== null && typeof ref === "object" && typeof (ref as { num?: unknown }).num === "number") {
    try {
      const index = await doc.getPageIndex(ref);
      if (typeof index === "number" && Number.isInteger(index) && index >= 0) page = index + 1;
    } catch {
      return null;
    }
  }
  if (page === null) return null;
  const total = Number.isFinite(totalPages) ? Math.floor(totalPages) : 0;
  if (page < 1 || page > total) return null;
  return page;
}

export const TEXT_PAGED_GAP = 48;
export const TEXT_PAGED_MIN_WIDTH = 200;

/** Column stride used by layoutTextPages/textPageTo: host width (min 200) + gap. */
export function textColumnStride(hostWidth: number, gap = TEXT_PAGED_GAP): number {
  const width = Number.isFinite(hostWidth)
    ? Math.max(TEXT_PAGED_MIN_WIDTH, hostWidth)
    : TEXT_PAGED_MIN_WIDTH;
  return width + gap;
}

/**
 * Absolute page of an element in the multi-column paged text view.
 * `offsetLeft` is elementRect.left - contentRect.left measured while the
 * content is translated to `currentPage`; adding the translated columns gives
 * the element's column, floor-divided by the stride.
 */
export function textColumnPage(
  offsetLeft: number,
  currentPage: number,
  hostWidth: number,
  totalPages: number,
  gap = TEXT_PAGED_GAP,
): number {
  const stride = textColumnStride(hostWidth, gap);
  const page = Number.isFinite(currentPage) ? Math.max(1, Math.round(currentPage)) : 1;
  const translated = page - 1;
  const columnX = (Number.isFinite(offsetLeft) ? offsetLeft : 0) + translated * stride;
  return clampPage(Math.floor(columnX / stride) + 1, totalPages);
}
