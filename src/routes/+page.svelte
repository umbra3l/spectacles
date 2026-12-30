<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { formatAdded, formatBytes, formatFormat, formatName, titleFromPath } from "$lib/format";
  import {
    filterBooks,
    formatCounts,
    sortBooks,
    type FormatFilter,
    type LibraryBook,
    type SortMode,
  } from "$lib/library";

  interface ImportSummary {
    scanned: number;
    imported: number;
    alreadyPresent: number;
  }

  const FORMAT_ORDER: LibraryBook["format"][] = ["epub", "pdf", "markdown", "txt"];

  let books = $state<LibraryBook[]>([]);
  let loading = $state(true);
  let importing = $state(false);
  let error = $state<string | null>(null);
  let status = $state<string | null>(null);

  let query = $state("");
  let formatFilter = $state<FormatFilter>("all");
  let sortMode = $state<SortMode>("newest");
  let selectedHash = $state<string | null>(null);

  async function refresh() {
    books = await invoke<LibraryBook[]>("list_books");
  }

  onMount(async () => {
    try {
      await refresh();
    } catch (cause) {
      error = `Could not load the library: ${String(cause)}`;
    } finally {
      loading = false;
    }
  });

  function plural(count: number, word: string) {
    return `${count} ${word}${count === 1 ? "" : "s"}`;
  }

  async function importFolder() {
    if (importing) return;
    error = null;
    status = null;

    let root: string | null = null;
    try {
      const selected = await open({ directory: true, multiple: false, title: "Import a folder" });
      root = typeof selected === "string" ? selected : null;
    } catch (cause) {
      error = `Could not open the folder picker: ${String(cause)}`;
      return;
    }
    if (!root) return;

    importing = true;
    try {
      const summary = await invoke<ImportSummary>("import_directory", { root });
      await refresh();
      if (summary.imported === 0) {
        status =
          summary.alreadyPresent > 0
            ? `Nothing new — all ${plural(summary.scanned, "book")} already indexed.`
            : "No supported files in that folder.";
      } else {
        const already = summary.alreadyPresent ? ` · ${summary.alreadyPresent} already present` : "";
        status = `Imported ${plural(summary.imported, "book")}${already}.`;
      }
    } catch (cause) {
      error = `Import failed: ${String(cause)}`;
    } finally {
      importing = false;
    }
  }

  function clearFilters() {
    query = "";
    formatFilter = "all";
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") selectedHash = null;
  }

  const counts = $derived(formatCounts(books));
  const visible = $derived(sortBooks(filterBooks(books, query, formatFilter), sortMode));
  const selected = $derived(visible.find((book) => book.hash === selectedHash) ?? null);
  const totalSize = $derived(books.reduce((sum, book) => sum + book.size, 0));
  const viewTitle = $derived(
    formatFilter === "all" ? "Library" : formatName(formatFilter),
  );
  const viewCount = $derived(
    visible.length === books.length
      ? `${plural(books.length, "book")} · ${formatBytes(totalSize)}`
      : `${visible.length} of ${plural(books.length, "book")}`,
  );
</script>

<svelte:head>
  <title>Spectacles</title>
</svelte:head>

<svelte:window onkeydown={onKeydown} />

<div class="shell">
  <aside class="sidebar">
    <div class="brand">
      <span class="wordmark">Spectacles</span>
      <span class="tagline">Local reading library</span>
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
        <span>All books</span>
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
              <span class="swatch" data-format={format} aria-hidden="true"></span>{formatName(format)}
            </span>
            <span class="nav-count">{counts[format]}</span>
          </button>
        {/each}
      {/if}
    </nav>

    <div class="sidebar-foot">
      <p class="sync-state"><span class="dot" aria-hidden="true"></span>Local only</p>
      <p class="sync-note">Sync not configured</p>
    </div>
  </aside>

  <section class="main">
    <header class="topbar">
      <div class="view-head">
        <h1 class="view-title">{viewTitle}</h1>
        {#if !loading}<span class="view-count">{viewCount}</span>{/if}
      </div>

      <div class="controls">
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

        {#if !loading && books.length > 0}
          <button class="action" type="button" onclick={importFolder} disabled={importing}>
            {importing ? "Importing…" : "Import folder"}<span class="arrow" aria-hidden="true">→</span>
          </button>
        {/if}
      </div>
    </header>

    <div class="workspace">
      {#if loading}
        <p class="loading">Opening the catalogue…</p>
      {:else if books.length === 0}
        <div class="empty">
          <div class="empty-copy">
            <h2>Nothing<br />on the shelf<br />yet.</h2>
            <p class="lede">
              Choose a folder of books and Spectacles will index what is inside — one catalogue, stored
              on this machine.
            </p>
          </div>
          <aside class="field-card">
            <div>
              <p class="field-label">What goes in</p>
              <p class="field-formats">EPUB<br />PDF<br />MD</p>
            </div>
            <div class="field-foot">
              <p class="field-note">
                Content-hashed with BLAKE3, indexed in SQLite. No account. No network.
              </p>
              <button class="action" type="button" onclick={importFolder} disabled={importing}>
                {importing ? "Importing…" : "Import a folder"}
                <span class="arrow" aria-hidden="true">→</span>
              </button>
            </div>
          </aside>
        </div>
      {:else}
        <div class="list-pane">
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
                <li>
                  <button
                    class="row"
                    class:selected={selectedHash === book.hash}
                    type="button"
                    aria-pressed={selectedHash === book.hash}
                    title={book.path}
                    onclick={() => (selectedHash = selectedHash === book.hash ? null : book.hash)}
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

        {#if selected}
          <aside class="detail" aria-label="Book details">
            <div class="plate" data-format={selected.format} aria-hidden="true">
              <span class="plate-format">{formatFormat(selected.format)}</span>
              <span class="plate-initial">{titleFromPath(selected.path).charAt(0).toUpperCase()}</span>
            </div>
            <h2 class="detail-title">{titleFromPath(selected.path)}</h2>
            <dl class="facts">
              <div><dt>Format</dt><dd>{formatName(selected.format)}</dd></div>
              <div><dt>Size</dt><dd>{formatBytes(selected.size)}</dd></div>
              <div><dt>Added</dt><dd>{formatAdded(selected.addedAt)}</dd></div>
              <div><dt>Hash</dt><dd class="mono break">{selected.hash.slice(0, 16)}…</dd></div>
              <div><dt>Path</dt><dd class="mono break">{selected.path}</dd></div>
            </dl>
          </aside>
        {/if}
      {/if}
    </div>

    <footer class="statusbar">
      <span class="status-left">
        <span class="dot" class:error={!!error} aria-hidden="true"></span>
        {error ? "Error" : importing ? "Working" : "Ready"}
      </span>
      <span class="status-right" class:error={!!error} role="status" aria-live="polite">
        {error ?? status ?? ""}
      </span>
    </footer>
  </section>
</div>

<style>
  :global(body) {
    overflow: hidden;
  }

  .shell {
    display: grid;
    grid-template-columns: 228px minmax(0, 1fr);
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
  }

  /* ---------- Sidebar ---------- */

  .sidebar {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1.5px solid var(--ink);
    background: var(--surface);
  }

  .brand {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 18px 20px 16px;
    border-bottom: 1.5px solid var(--ink);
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
    font-size: 9px;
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
      background 0.12s ease,
      color 0.12s ease;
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
    gap: 8px;
  }

  .nav-count {
    font-family: var(--f-mono);
    font-size: 11px;
    opacity: 0.65;
  }

  .nav-item.active .swatch {
    background: var(--paper);
  }

  .nav-item.active .swatch[data-format="markdown"],
  .nav-item.active .swatch[data-format="txt"] {
    background: transparent;
    border-color: var(--paper);
  }

  .sidebar-foot {
    margin-top: auto;
    padding: 14px 20px 16px;
    border-top: 1.5px solid var(--ink);
  }

  .sync-state {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 4px;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }

  .sync-note {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  /* ---------- Main pane ---------- */

  .main {
    display: flex;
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

  .search input {
    width: 180px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--ink);
    font-size: 13px;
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
      background 0.15s ease,
      border-color 0.15s ease,
      color 0.15s ease;
  }

  .action:hover:not(:disabled) {
    background: var(--field);
    border-color: var(--field);
    color: var(--on-field);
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

  .workspace {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .loading {
    margin: 24px clamp(16px, 2.4vw, 28px);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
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
    transition: background 0.12s ease;
  }

  .row:hover {
    background: color-mix(in srgb, var(--ink) 5%, transparent);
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

  /* ---------- Detail inspector ---------- */

  .detail {
    flex: none;
    width: 320px;
    padding: 20px 24px 28px;
    border-left: 1.5px solid var(--ink);
    overflow-y: auto;
  }

  .plate {
    position: relative;
    display: flex;
    align-items: flex-end;
    aspect-ratio: 4 / 3;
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

  /* ---------- Status bar ---------- */

  .statusbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 8px clamp(16px, 2.4vw, 28px);
    border-top: 1.5px solid var(--ink);
    font-family: var(--f-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .status-left {
    display: flex;
    align-items: center;
    white-space: nowrap;
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    margin-right: 8px;
    background: var(--field);
  }

  .dot.error {
    background: var(--danger);
  }

  .status-right {
    overflow: hidden;
    color: var(--muted);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status-right.error {
    color: var(--danger);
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

  @media (max-width: 980px) {
    .detail {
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
    .shell {
      grid-template-columns: 1fr;
    }

    .sidebar {
      display: none;
    }

    .topbar {
      flex-wrap: wrap;
    }

    .empty {
      grid-template-columns: 1fr;
    }

    .field-card {
      min-height: 0;
    }

    .statusbar {
      font-size: 9px;
    }
  }
</style>
