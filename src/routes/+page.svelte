<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { formatBytes, formatFormat, titleFromPath } from "$lib/format";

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
            ? `Nothing new — all ${plural(summary.scanned, "book")} already in your library.`
            : "No supported files found in that folder.";
      } else {
        const already = summary.alreadyPresent ? ` · ${summary.alreadyPresent} already present` : "";
        status = `Added ${plural(summary.imported, "book")}${already}.`;
      }
    } catch (cause) {
      error = `Import failed: ${String(cause)}`;
    } finally {
      importing = false;
    }
  }

  const totalSize = $derived(books.reduce((sum, book) => sum + book.size, 0));
</script>

<svelte:head>
  <title>Spectacles</title>
</svelte:head>

<div class="app">
  <header class="topbar">
    <div class="brand">
      <span class="mark" aria-hidden="true"></span>
      <h1>Spectacles</h1>
      <span class="tagline">Read locally</span>
    </div>
    <button class="import" onclick={importFolder} disabled={importing}>
      {importing ? "Importing…" : "Import folder"}
    </button>
  </header>

  <main>
    {#if loading}
      <p class="hint" aria-live="polite">Opening your library…</p>
    {:else if books.length === 0}
      <section class="empty">
        <p class="eyebrow">Library</p>
        <h2>Nothing here yet.</h2>
        <p class="lede">
          Point Spectacles at a folder of EPUBs, PDFs, or Markdown files. They are hashed, catalogued,
          and stored on this device — no account, no network.
        </p>
        <button class="import" onclick={importFolder} disabled={importing}>
          {importing ? "Importing…" : "Import folder"}
        </button>
      </section>
    {:else}
      <section class="shelf" aria-label="Library">
        <p class="eyebrow">
          {plural(books.length, "book")} · {formatBytes(totalSize)}
        </p>
        <ul class="grid">
          {#each books as book (book.hash)}
            <li>
              <article class="card" title={book.path}>
                <div class="cover" data-format={book.format}>
                  <span class="initial" aria-hidden="true">{titleFromPath(book.path).charAt(0).toUpperCase()}</span>
                  <span class="badge">{formatFormat(book.format)}</span>
                </div>
                <h3>{titleFromPath(book.path)}</h3>
                <p class="meta">{formatFormat(book.format)} · {formatBytes(book.size)}</p>
              </article>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  </main>

  {#if error || status}
    <p class="toast" class:error={!!error} role="status" aria-live="polite">
      {error ?? status}
    </p>
  {/if}
</div>

<style>
  .app {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
  }

  .topbar {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 18px clamp(20px, 4vw, 48px);
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--paper) 92%, transparent);
    backdrop-filter: blur(10px);
  }

  .brand {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }

  .mark {
    align-self: center;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--field);
  }

  h1 {
    margin: 0;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: 28px;
    line-height: 1;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .tagline {
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .import {
    border: 1px solid var(--ink);
    border-radius: var(--pill);
    background: var(--ink);
    color: var(--paper);
    padding: 9px 18px;
    font-size: 14px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background 0.15s ease,
      border-color 0.15s ease,
      transform 0.15s ease;
  }

  .import:hover:not(:disabled) {
    background: var(--field);
    border-color: var(--field);
  }

  .import:active:not(:disabled) {
    transform: translateY(1px);
  }

  .import:disabled {
    opacity: 0.55;
    cursor: default;
  }

  main {
    flex: 1;
    width: min(1160px, 100%);
    margin: 0 auto;
    padding: clamp(24px, 5vw, 56px) clamp(20px, 4vw, 48px) 96px;
  }

  .eyebrow {
    margin: 0 0 12px;
    font-family: var(--f-mono);
    font-size: 11px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .empty {
    max-width: 540px;
    padding-top: clamp(24px, 11vh, 120px);
  }

  .empty h2 {
    margin: 0 0 18px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(46px, 7vw, 84px);
    line-height: 0.92;
    letter-spacing: -0.01em;
    text-transform: uppercase;
  }

  .lede {
    margin: 0 0 28px;
    max-width: 46ch;
    font-size: 17px;
    line-height: 1.55;
    color: var(--muted);
  }

  .hint {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 12px;
    color: var(--muted);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(156px, 1fr));
    gap: clamp(16px, 2.4vw, 28px);
    margin: 20px 0 0;
    padding: 0;
    list-style: none;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cover {
    position: relative;
    display: flex;
    align-items: flex-end;
    aspect-ratio: 2 / 3;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius-m);
    background: var(--surface);
    overflow: hidden;
    transition:
      transform 0.18s ease,
      box-shadow 0.18s ease;
  }

  .card:hover .cover {
    transform: translateY(-2px);
    box-shadow: 0 12px 26px -20px color-mix(in srgb, var(--ink) 60%, transparent);
  }

  .initial {
    position: absolute;
    top: 2px;
    right: 8px;
    font-family: var(--f-display);
    font-weight: 800;
    font-size: clamp(56px, 7vw, 88px);
    line-height: 0.85;
    color: color-mix(in srgb, var(--ink) 10%, transparent);
    user-select: none;
  }

  .badge {
    position: relative;
    padding: 3px 6px;
    border-radius: var(--radius-s);
    background: var(--field);
    color: var(--on-field);
    font-family: var(--f-mono);
    font-size: 10px;
    font-weight: 500;
    letter-spacing: 0.08em;
  }

  .cover[data-format="pdf"] .badge {
    background: var(--ink);
    color: var(--paper);
  }

  .cover[data-format="markdown"] .badge,
  .cover[data-format="txt"] .badge {
    background: transparent;
    color: var(--ink);
    border: 1px solid var(--ink);
  }

  h3 {
    margin: 0;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 14px;
    font-weight: 500;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  .meta {
    margin: 0;
    font-family: var(--f-mono);
    font-size: 11px;
    color: var(--muted);
  }

  .toast {
    position: fixed;
    left: 50%;
    bottom: 24px;
    transform: translateX(-50%);
    max-width: min(92vw, 560px);
    margin: 0;
    padding: 10px 16px;
    border-radius: var(--pill);
    background: var(--ink);
    color: var(--paper);
    font-size: 13px;
    box-shadow: 0 14px 34px -22px color-mix(in srgb, var(--ink) 70%, transparent);
  }

  .toast.error {
    background: var(--danger);
    color: #fff;
  }

  @media (max-width: 560px) {
    .tagline {
      display: none;
    }

    .grid {
      grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    }
  }
</style>
