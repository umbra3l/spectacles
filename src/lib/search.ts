/**
 * Pure helpers for in-book search: literal case-insensitive matching with
 * original offsets, excerpt clipping, PDF text extraction, and EPUB search
 * event flattening. No DOM access here so everything runs under Vitest node.
 */

export interface SearchExcerpt {
  pre: string;
  match: string;
  post: string;
}

export type BookSearchTarget =
  | { kind: "epub"; cfi: string }
  | { kind: "pdf"; page: number }
  | { kind: "text"; start: number; end: number };

export interface BookSearchResult {
  id: string;
  label: string;
  excerpt: SearchExcerpt;
  target: BookSearchTarget;
}

export type SearchPhase = "idle" | "running" | "done" | "error";

export interface SearchMatch {
  start: number;
  end: number;
}

export interface SearchProgress {
  done: number;
  total: number;
}

export const SEARCH_MIN_QUERY = 2;
export const SEARCH_RESULT_CAP = 100;
export const SEARCH_CONTEXT_LENGTH = 56;

export function normalizeSearchQuery(raw: string): string {
  return raw.trim();
}

export function isSearchableQuery(raw: string): boolean {
  return normalizeSearchQuery(raw).length >= SEARCH_MIN_QUERY;
}

export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function matcherFor(query: string): RegExp {
  const pattern = escapeRegExp(query);
  try {
    return new RegExp(pattern, "giu");
  } catch {
    // Lone surrogates cannot be matched in unicode mode.
    return new RegExp(pattern, "gi");
  }
}

/** Non-overlapping literal matches of `rawQuery` in `text`, with original offsets. */
export function findLiteralMatches(
  text: string,
  rawQuery: string,
  limit = Number.POSITIVE_INFINITY,
): SearchMatch[] {
  const query = normalizeSearchQuery(rawQuery);
  const max = Number.isFinite(limit) ? Math.max(0, Math.floor(limit)) : Number.POSITIVE_INFINITY;
  if (!query || max === 0 || !text) return [];
  const matcher = matcherFor(query);
  const matches: SearchMatch[] = [];
  let found = matcher.exec(text);
  while (found && matches.length < max) {
    if (found[0].length === 0) {
      matcher.lastIndex += 1;
    } else {
      matches.push({ start: found.index, end: found.index + found[0].length });
    }
    found = matcher.exec(text);
  }
  return matches;
}

const collapseWhitespace = (value: string) => value.replace(/\s+/g, " ");

/** Build pre/match/post with normalized whitespace and clipped context. */
export function buildExcerpt(
  text: string,
  start: number,
  end: number,
  context = SEARCH_CONTEXT_LENGTH,
): SearchExcerpt {
  const length = text.length;
  const from = Math.max(0, Math.min(length, Math.floor(Number.isFinite(start) ? start : 0)));
  const to = Math.max(from, Math.min(length, Math.floor(Number.isFinite(end) ? end : from)));
  const size = Number.isFinite(context)
    ? Math.max(0, Math.floor(context))
    : SEARCH_CONTEXT_LENGTH;
  const preSource = text.slice(Math.max(0, from - size * 4), from);
  let pre = collapseWhitespace(preSource).trimStart();
  const preTruncated = from > preSource.length || pre.length > size;
  if (pre.length > size) pre = pre.slice(-size);
  const postSource = text.slice(to, Math.min(length, to + size * 4));
  let post = collapseWhitespace(postSource).trimEnd();
  const postTruncated = to + postSource.length < length || post.length > size;
  if (post.length > size) post = post.slice(0, size);
  return {
    pre: preTruncated ? `…${pre}` : pre,
    match: collapseWhitespace(text.slice(from, to)),
    post: postTruncated ? `${post}…` : post,
  };
}

export interface ResultOptions {
  cap?: number;
  context?: number;
}

function matchResults(
  text: string,
  rawQuery: string,
  make: (match: SearchMatch, index: number) => Pick<BookSearchResult, "id" | "label" | "target">,
  options: ResultOptions = {},
): { results: BookSearchResult[]; truncated: boolean } {
  const query = normalizeSearchQuery(rawQuery);
  if (!isSearchableQuery(query)) return { results: [], truncated: false };
  const cap = Number.isFinite(options.cap)
    ? Math.max(0, Math.floor(options.cap as number))
    : SEARCH_RESULT_CAP;
  const matches = findLiteralMatches(text, query, cap + 1);
  const sliced = matches.slice(0, cap);
  const results = sliced.map((match, index) => ({
    ...make(match, index),
    excerpt: buildExcerpt(text, match.start, match.end, options.context),
  }));
  return { results, truncated: matches.length > cap };
}

/** Matches in rendered text, targeting character offsets in that same text. */
export function buildTextSearchResults(
  text: string,
  rawQuery: string,
  options: ResultOptions = {},
): { results: BookSearchResult[]; truncated: boolean } {
  return matchResults(
    text,
    rawQuery,
    (match) => ({
      id: `text-${match.start}`,
      label: "",
      target: { kind: "text", start: match.start, end: match.end },
    }),
    options,
  );
}

/** Matches on one PDF page, targeting the 1-based page number. */
export function pdfPageResults(
  page: number,
  text: string,
  rawQuery: string,
  options: ResultOptions = {},
): { results: BookSearchResult[]; truncated: boolean } {
  const pageNumber = Number.isFinite(page) ? Math.max(1, Math.floor(page)) : 1;
  return matchResults(
    text,
    rawQuery,
    (match, index) => ({
      id: `pdf-${pageNumber}-${index}`,
      label: `Page ${pageNumber}`,
      target: { kind: "pdf", page: pageNumber },
    }),
    options,
  );
}

export interface PdfTextItemLike {
  str?: unknown;
  hasEOL?: unknown;
}

/** Join pdf.js text-content items: append `str`, append a newline on `hasEOL`. */
export function pdfItemsToText(items: readonly unknown[] | null | undefined): string {
  if (!Array.isArray(items)) return "";
  let text = "";
  for (const raw of items) {
    if (!raw || typeof raw !== "object") continue;
    const item = raw as PdfTextItemLike;
    if (typeof item.str === "string") text += item.str;
    if (item.hasEOL === true) text += "\n";
  }
  return text;
}

export interface EpubSearchSubitem {
  cfi?: unknown;
  excerpt?: { pre?: unknown; match?: unknown; post?: unknown } | null;
}

/**
 * Flatten one `view.search()` section group into results. `startIndex` is how
 * many results were already accepted so ids stay unique and the cap applies
 * across chapters; `count` is how many valid subitems the group had.
 */
export function epubResultsFromSubitems(
  label: unknown,
  subitems: unknown,
  startIndex = 0,
  cap = SEARCH_RESULT_CAP,
): { results: BookSearchResult[]; count: number; truncated: boolean } {
  const before = Number.isFinite(startIndex) ? Math.max(0, Math.floor(startIndex)) : 0;
  const limit = Number.isFinite(cap) ? Math.max(0, Math.floor(cap)) : SEARCH_RESULT_CAP;
  if (!Array.isArray(subitems)) return { results: [], count: 0, truncated: false };
  const sectionLabel = typeof label === "string" ? label.trim() : "";
  const clean = (value: unknown) => (typeof value === "string" ? value : "");
  const results: BookSearchResult[] = [];
  let count = 0;
  for (const raw of subitems) {
    if (!raw || typeof raw !== "object") continue;
    const item = raw as EpubSearchSubitem;
    const cfi = typeof item.cfi === "string" ? item.cfi : "";
    if (!cfi) continue;
    count += 1;
    if (before + results.length >= limit) continue;
    const excerpt =
      item.excerpt && typeof item.excerpt === "object"
        ? (item.excerpt as Record<string, unknown>)
        : {};
    results.push({
      id: `epub-${before + results.length}`,
      label: sectionLabel,
      excerpt: {
        pre: clean(excerpt.pre),
        match: clean(excerpt.match),
        post: clean(excerpt.post),
      },
      target: { kind: "epub", cfi },
    });
  }
  return { results, count, truncated: before + count > limit };
}

/** Map an EPUB search progress fraction (0..1) to completed sections. */
export function epubScanProgress(progress: unknown, totalSections: unknown): SearchProgress | null {
  const total =
    typeof totalSections === "number" && Number.isFinite(totalSections)
      ? Math.floor(totalSections)
      : 0;
  const fraction =
    typeof progress === "number" && Number.isFinite(progress)
      ? Math.min(1, Math.max(0, progress))
      : null;
  if (fraction === null || total <= 0) return null;
  return { done: Math.min(total, Math.max(1, Math.round(fraction * total))), total };
}
