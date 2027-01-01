# spectacles-core

Platform-independent Rust core of Spectacles. The Tauri desktop/Android shell in
`src-tauri` re-exports these modules, and native apps (the future `native/android`
Compose app) consume them through UniFFI.

## Modules

- `store` — SQLite library store (books, progress, annotations, bookmarks, collections, sync state).
- `library` — scans folders/files for supported book formats (`epub`, `pdf`, `markdown`, `txt`).
- `import` — import, remove, read/save text, rekey-on-edit and all library mutations.
- `preview` — PDF/EPUB cover rendering and on-disk preview cache.
- `sync` — sync server auth and two-way sync (progress, notes, collections, books).
- `uniffi_api` — UniFFI exposure: `SpectaclesCore` object plus DTO records.

## UniFFI surface (Kotlin package `com.umbra3l.spectacles.core`)

`SpectaclesCore(dataDir: String)` opens/creates `library.db`, `previews/` and `books/` under
`dataDir` (same layout as the Tauri app data dir). All methods block on I/O; call them from a
background dispatcher such as `Dispatchers.IO` in Kotlin.

- Books: `listBooks`, `importFiles`, `importDirectory`, `removeBook`, `readBookBytes`,
  `readText`, `saveBookText`, `ensurePreview`, `downloadBook`
- Progress: `listProgress`, `saveProgress`
- Annotations: `listAnnotations`, `addAnnotation`, `updateAnnotation`, `deleteAnnotation`
- Bookmarks: `listBookmarks`, `addBookmark`, `deleteBookmark`
- Collections: `listCollections`, `listCollectionBooks`, `createCollection`,
  `renameCollection`, `deleteCollection`, `addBookToCollection`, `removeBookFromCollection`
- Sync: `syncStatus`, `syncRegister`, `syncLogin`, `syncLogout`, `syncNow`

Errors are thrown as `SpectaclesException` (flat message). Records: `Book`, `Progress`,
`Annotation`, `Bookmark`, `Collection`, `CollectionBook`, `ImportSummary`, `SyncInfo`,
`SyncSummary`.

## Regenerating Kotlin bindings

Bindings are generated from the built cdylib; do not commit the generated `.kt` file.
Requires host Rust toolchain only (no Android SDK). On Linux the cdylib is
`target/debug/libspectacles_core.so` (`libspectacles_core.dylib` on macOS).

```sh
cd crates/spectacles-core
cargo build
cargo run --features uniffi-bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libspectacles_core.so \
  --language kotlin --out-dir /tmp/spectacles-core-bindings --no-format
```

Output: `/tmp/spectacles-core-bindings/com/umbra3l/spectacles/core/spectacles_core.kt`
(the single-file JNA-based UniFFI binding). The package name and `cdylib_name =
"spectacles_core"` come from `uniffi.toml`; keep them inside this crate directory when the
generator runs so `cargo metadata` can find `uniffi.toml`.
