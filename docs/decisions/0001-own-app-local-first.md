# 0001 — Own app, local-first

## Context
No fork. Offline-first reader for Linux and Android; sync is optional.

## Decision
Tauri 2 + Svelte 5 + TypeScript. Renderers: foliate-js (EPUB), PDF.js (PDF),
marked (Markdown). SQLite is the source of truth; library files content-addressed.

## Invariants
- The app works fully with no network and no account.
- The sync server is an optional replica, never a dependency.
- File drop, share sheet, downloads: one import pipeline.

## Consequences
UI in TypeScript; native PDF engine later if PDF.js is too slow;
sync server written separately in Rust.

## Status
Accepted
