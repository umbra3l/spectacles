<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { formatAdded, formatBytes, formatFormat, titleFromPath } from "$lib/format";

  interface StoredBook {
    hash: string;
    path: string;
    format: "epub" | "pdf" | "markdown" | "txt";
    size: number;
    addedAt: number;
  }

  interface ImportSummary {
    scanned: number;
    imported: number;
    alreadyPresent: number;
  }

  let books = $state<StoredBook[]>([]);
  let loading = $state(true);
  let importing = $state(false);
  let error = $state<string | null>(null);
  let status = $state<string | null>(null);

  async function refresh() {
    books = await invoke<StoredBook[]>("list_books");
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

  const totalSize = $derived(books.reduce((sum, book) => sum + book.size, 0));
  const idleSummary = $derived(
    books.length > 0 ? `${plural(books.length, "book")} · ${formatBytes(totalSize)}` : "No books yet",
  );
</script>

<svelte:head>
  <title>Spectacles</title>
</svelte:head>

<div class="app">
  <header class="masthead">
    <div>
      <h1>Spectacles</h1>
      <p class="kicker">Local reading library</p>
    </div>
    <div class="masthead-stats" aria-hidden="true">
      <span class="count">{String(books.length).padStart(2, "0")}</span>
      <span class="count-label">
        {books.length === 1 ? "book" : "books"}<br />{formatBytes(totalSize)} on this machine
      </span>
    </div>
    {#if !loading && books.length > 0}
      <button class="action" type="button" onclick={importFolder} disabled={importing}>
        {importing ? "Importing…" : "Import folder"} <span class="arrow" aria-hidden="true">→</span>
      </button>
    {/if}
  </header>

  <main>
    {#if loading}
      <p class="loading">Opening the catalogue…</p>
    {:else if books.length === 0}
      <section class="empty" aria-label="Empty library">
        <div class="empty-copy">
          <h2>Nothing<br />on the shelf<br />yet.</h2>
          <p class="lede">
            Choose a folder of books and Spectacles will index what is inside — one catalogue, stored on
            this machine.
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
      </section>
    {:else}
      <section class="shelf" aria-label="Library index">
        <div class="index-head">
          <h2>Index</h2>
          <span>newest first</span>
        </div>
        <table class="index">
          <thead>
            <tr>
              <th class="num" scope="col">
                <span aria-hidden="true">№</span><span class="sr-only">Number</span>
              </th>
              <th scope="col">Title</th>
              <th scope="col">Format</th>
              <th class="size" scope="col">Size</th>
              <th class="added" scope="col">Added</th>
            </tr>
          </thead>
          <tbody>
            {#each books as book, index (book.hash)}
              <tr>
                <td class="num">{String(index + 1).padStart(2, "0")}</td>
                <td class="title" title={book.path}>{titleFromPath(book.path)}</td>
                <td class="format">
                  <span class="swatch" data-format={book.format} aria-hidden="true"></span>{formatFormat(
                    book.format,
                  )}
                </td>
                <td class="size">{formatBytes(book.size)}</td>
                <td class="added">{formatAdded(book.addedAt)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </section>
    {/if}
  </main>

  <footer class="statusbar">
    <span class="status-left">
      <span class="dot" class:error={!!error} aria-hidden="true"></span>
      {error ? "Error" : importing ? "Working" : "Ready"} · local only
    </span>
    <span class="status-right" class:error={!!error} role="status" aria-live="polite">
      {error ?? status ?? idleSummary}
    </span>
  </footer>
</div>

<style>
  .app {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
  }

  /* Masthead: oversized wordmark, big count, hard-edged action. */
  .masthead {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: end;
    column-gap: clamp(16px, 3vw, 48px);
    padding: clamp(20px, 3vw, 36px) clamp(20px, 4vw, 48px) 16px;
    border-bottom: 2px solid var(--ink);
  }

  .masthead h1 {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(48px, 7vw, 92px);
    line-height: 0.8;
    letter-spacing: 0.01em;
    text-transform: uppercase;
  }

  .kicker {
    margin: 10px 0 0;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .masthead-stats {
    display: flex;
    align-items: flex-end;
    gap: 10px;
  }

  .count {
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(48px, 6vw, 80px);
    line-height: 0.78;
  }

  .count-label {
    padding-bottom: 4px;
    font-family: var(--f-mono);
    font-size: 10px;
    line-height: 1.55;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .action {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    padding: 13px 16px;
    border: 1.5px solid var(--ink);
    border-radius: 0;
    background: var(--ink);
    color: var(--paper);
    font-family: var(--f-mono);
    font-size: 12px;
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
    font-size: 16px;
    line-height: 1;
  }

  main {
    flex: 1;
    width: min(1280px, 100%);
    margin: 0 auto;
    padding: clamp(20px, 4vw, 44px) clamp(20px, 4vw, 48px) clamp(40px, 6vw, 72px);
  }

  .loading {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 12px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }

  /* Empty state: poster-left, solid field-blue card on the right. */
  .empty {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(280px, 0.85fr);
    gap: clamp(20px, 4vw, 56px);
    align-items: stretch;
    padding-top: clamp(8px, 3vh, 32px);
  }

  .empty h2 {
    margin: 0 0 clamp(18px, 3vw, 32px);
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(56px, 9.5vw, 128px);
    line-height: 0.84;
    letter-spacing: -0.005em;
    text-transform: uppercase;
  }

  .lede {
    margin: 0;
    max-width: 36ch;
    font-size: clamp(16px, 1.4vw, 19px);
    line-height: 1.5;
    color: var(--muted);
  }

  .field-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 28px;
    min-height: 340px;
    padding: clamp(20px, 2.6vw, 32px);
    background: var(--field);
    color: var(--on-field);
  }

  .field-label {
    margin: 0 0 12px;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }

  .field-formats {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(44px, 5.5vw, 76px);
    line-height: 0.84;
    text-transform: uppercase;
  }

  .field-foot {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 18px;
  }

  .field-note {
    margin: 0;
    max-width: 30ch;
    font-size: 14px;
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

  /* Index: a catalogue table, not a card grid. */
  .index-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
    margin: 0 0 12px;
  }

  .index-head h2 {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(34px, 4vw, 48px);
    line-height: 0.85;
    text-transform: uppercase;
  }

  .index-head span {
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .index {
    width: 100%;
    border-collapse: collapse;
  }

  .index th {
    padding: 0 12px 10px;
    border-bottom: 2px solid var(--ink);
    font-family: var(--f-mono);
    font-size: 11px;
    font-weight: 400;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    text-align: left;
    color: var(--muted);
  }

  .index td {
    padding: 16px 12px;
    border-bottom: 1px solid var(--line);
    vertical-align: baseline;
  }

  .index th:first-child,
  .index td:first-child {
    padding-left: 0;
  }

  .index th:last-child,
  .index td:last-child {
    padding-right: 0;
  }

  .index .num {
    width: 68px;
  }

  .index td.num {
    font-family: var(--f-display);
    font-weight: 700;
    font-size: 30px;
    line-height: 0.8;
    color: var(--muted);
  }

  .index td.title {
    font-size: clamp(18px, 1.6vw, 22px);
    font-weight: 500;
    letter-spacing: -0.01em;
    line-height: 1.25;
  }

  .index .format,
  .index .size,
  .index .added {
    font-family: var(--f-mono);
    font-size: 12px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .index td.format {
    width: 110px;
  }

  .index .size {
    width: 100px;
    color: var(--muted);
  }

  .index .added {
    width: 130px;
    color: var(--muted);
  }

  .swatch {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 8px;
    background: var(--field);
  }

  .swatch[data-format="pdf"] {
    background: var(--ink);
  }

  .swatch[data-format="markdown"],
  .swatch[data-format="txt"] {
    background: transparent;
    border: 1px solid var(--ink);
  }

  .index tbody tr {
    transition: background 0.12s ease;
  }

  .index tbody tr:hover {
    background: color-mix(in srgb, var(--ink) 5%, transparent);
  }

  .index tbody tr:last-child td {
    border-bottom: 2px solid var(--ink);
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

  /* Status line replaces the floating toast. */
  .statusbar {
    position: sticky;
    bottom: 0;
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 10px clamp(20px, 4vw, 48px);
    border-top: 1.5px solid var(--ink);
    background: var(--paper);
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .status-left {
    display: flex;
    align-items: center;
    white-space: nowrap;
  }

  .dot {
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

  @media (max-width: 860px) {
    .masthead {
      grid-template-columns: minmax(0, 1fr) auto;
    }

    .masthead-stats {
      display: none;
    }

    .empty {
      grid-template-columns: 1fr;
    }

    .field-card {
      min-height: 0;
    }

    .index .size,
    .index .added {
      display: none;
    }
  }

  @media (max-width: 560px) {
    .masthead {
      grid-template-columns: 1fr;
      row-gap: 14px;
    }

    .masthead .action {
      justify-content: space-between;
    }

    .statusbar {
      flex-direction: column;
      gap: 4px;
      font-size: 10px;
    }

    .status-right {
      text-align: left;
    }
  }
</style>
