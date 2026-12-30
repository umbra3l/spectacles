# Spectacles

A local-first reader for Linux and Android. One library for EPUBs, PDFs, and Markdown. Reading, progress, and optional self-hosted sync come next.

## Status

Early, but real: point the app at a folder and your books are scanned, content-addressed with BLAKE3, catalogued in SQLite, and shown on the shelf. Everything works offline with no account.

Next steps: the reader view (foliate-js for EPUB, PDF.js for PDF, marked for Markdown), reading-progress persistence, then an optional sync server and source plugins.

## Stack

- **App shell:** Tauri 2 — Rust backend, Linux + Android from one codebase.
- **UI:** SvelteKit + Svelte 5 runes + TypeScript; `@tauri-apps/plugin-dialog` for the folder picker.
- **Backend:** Rust — `walkdir` + `blake3` scanner, `rusqlite` (bundled SQLite, WAL, `user_version` migrations+).
- **Renderers (planned):** foliate-js (EPUB), PDF.js (PDF), marked (Markdown).

Architecture decisions live in [`docs/decisions/`](docs/decisions/). The UI uses the same paper/ink/field/signal tokens and self-hosted fonts as the portfolio; tokens are in `src/app.css`.

## Develop

Prerequisites: Rust (stable), pnpm, and Tauri's Linux libraries (`webkit2gtk-4.1`, `gtk3`, `librsvg`, `libayatana-appindicator`).

```sh
pnpm install
pnpm tauri dev                                   # run the app
cargo test --manifest-path src-tauri/Cargo.toml  # Rust tests
pnpm test                                        # frontend unit tests (Vitest)
pnpm check                                       # Svelte/TypeScript diagnostics
pnpm build                                       # frontend production build
```

Lint gates:

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Layout

```text
src/                     SvelteKit UI (library screen, tokens, formatting helpers)
src-tauri/src/library.rs folder scanner (dedupe by content hash)
src-tauri/src/store.rs   SQLite library store
src-tauri/src/import.rs  scan → store pipeline + listing
src-tauri/src/lib.rs     Tauri setup, state, commands
```
