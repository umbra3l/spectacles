# Spectacles sync server

Small, dependency-light HTTP service for syncing reading progress, highlights and
notes between your own devices. Local-first: clients keep their SQLite database
and this server is only an optional meeting point. Every row is scoped to the
authenticated account.

## Run

```sh
cd sync-server
cargo run --release -- --lan --db spectacles-sync.db
```

- `--lan` binds `0.0.0.0` so phones/laptops on the same network can reach it
  (default bind is `127.0.0.1`). Firewall note: open TCP port `8787` for your LAN.
- `--port` (default `8787`), `--db` (default `spectacles-sync.db`), `--host`.
- Expose it through Cloudflare Tunnel later with `cloudflared tunnel --url http://127.0.0.1:8787`
  or a named tunnel; the API is plain HTTPS/JSON, no code change needed.

In the app: open **Sync**, enter `http://<server-lan-ip>:8787`, and either create
an account (first device) or sign in with the same account (second device).

## API

- `GET /health`
- `POST /api/v1/register` `{username, password}` → `{token, username}`
- `POST /api/v1/login` `{username, password}` → `{token, username}`
- `POST /api/v1/logout` (Bearer)
- `GET /api/v1/me` (Bearer)
- `POST /api/v1/sync` (Bearer) `{cursor, progress[], annotations[]}` →
  `{cursor, progress[], annotations[]}` — pushes newer rows and returns rows
  changed since `cursor`.
- `GET /api/v1/books` (Bearer) → `{books: [{hash, name, format, size, deletedAt}]}`.
- `PUT /api/v1/books/{hash}` (Bearer, raw body, `X-Book-Name` percent-encoded,
  `X-Book-Format`) — streams the file to disk, verifies its BLAKE3 hash and
  upserts metadata (also clears a tombstone, resurrecting the book).
- `GET /api/v1/books/{hash}` (Bearer) — streams the file; 404 if not owned/deleted.
- `DELETE /api/v1/books/{hash}` (Bearer) — tombstones the book and removes the
  stored file; other devices remove it from their library on next sync.

Book files are stored under `books/<user-id>/<hash>` next to the database
(512 MB per-book limit). The app uploads local books the server lacks and
automatically downloads live server books missing locally, so importing on one
device populates the others.

Passwords are hashed with Argon2id; sessions are random 256-bit bearer tokens
stored hashed (SHA-256) with a 30-day expiry. Conflicts are last-write-wins by
`updatedAt`; deleted annotations and removed books are kept as tombstones
(`deletedAt`) so deletions propagate. A device with no books still syncs safely:
progress for books it does not have yet is skipped until the book arrives.

## Tests

```sh
cargo test
```
