use std::io::Read;

use serde_json::{Value, json};
use spectacles_sync::{Config, start};
use tempfile::TempDir;

struct TestServer {
    _dir: TempDir,
    base: String,
    db_path: std::path::PathBuf,
}

impl TestServer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("sync.db");
        let mut config = Config::new(&db_path);
        config.port = 0;
        let running = start(config).unwrap();
        let base = format!("http://{}", running.addr);
        Self {
            _dir: dir,
            base,
            db_path,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

fn call(method: &str, url: &str, token: Option<&str>, body: Option<Value>) -> (u16, Value) {
    let mut request = match method {
        "GET" => ureq::get(url),
        "POST" => ureq::post(url),
        "DELETE" => ureq::delete(url),
        other => panic!("unsupported method {other}"),
    };
    if let Some(token) = token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let result = match body {
        Some(body) => request.send_json(body),
        None => request.call(),
    };
    match result {
        Ok(response) => (
            response.status(),
            response.into_json::<Value>().unwrap_or(Value::Null),
        ),
        Err(ureq::Error::Status(status, response)) => {
            (status, response.into_json::<Value>().unwrap_or(Value::Null))
        }
        Err(error) => panic!("transport error: {error}"),
    }
}

fn register(server: &TestServer, username: &str, password: &str) -> String {
    let (status, body) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": username, "password": password })),
    );
    assert_eq!(status, 200, "register failed: {body}");
    body["token"].as_str().expect("token").to_string()
}

fn sync(
    server: &TestServer,
    token: &str,
    cursor: i64,
    progress: Value,
    annotations: Value,
) -> (u16, Value) {
    sync_ext(
        server,
        token,
        cursor,
        progress,
        annotations,
        json!([]),
        json!([]),
        json!([]),
    )
}

#[allow(clippy::too_many_arguments)]
fn sync_ext(
    server: &TestServer,
    token: &str,
    cursor: i64,
    progress: Value,
    annotations: Value,
    bookmarks: Value,
    collections: Value,
    collection_books: Value,
) -> (u16, Value) {
    call(
        "POST",
        &server.url("/api/v1/sync"),
        Some(token),
        Some(json!({
            "cursor": cursor,
            "progress": progress,
            "annotations": annotations,
            "bookmarks": bookmarks,
            "collections": collections,
            "collectionBooks": collection_books,
        })),
    )
}

#[test]
fn health_and_account_lifecycle() {
    let server = TestServer::new();

    let (status, body) = call("GET", &server.url("/health"), None, None);
    assert_eq!(status, 200);
    assert_eq!(body["status"], "ok");

    let (status, body) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": "alice", "password": "secret123" })),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["username"], "alice");
    let token = body["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64);

    let (status, _) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": "ALICE", "password": "secret123" })),
    );
    assert_eq!(status, 409, "usernames are case-insensitively unique");

    let (status, _) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": "ab", "password": "secret123" })),
    );
    assert_eq!(status, 400);
    let (status, _) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": "bad name", "password": "secret123" })),
    );
    assert_eq!(status, 400);
    let (status, _) = call(
        "POST",
        &server.url("/api/v1/register"),
        None,
        Some(json!({ "username": "carol", "password": "short" })),
    );
    assert_eq!(status, 400);

    let (status, _) = call(
        "POST",
        &server.url("/api/v1/login"),
        None,
        Some(json!({ "username": "alice", "password": "wrong-password" })),
    );
    assert_eq!(status, 401);

    // Login is case-insensitive on the username and returns the stored casing.
    let (status, body) = call(
        "POST",
        &server.url("/api/v1/login"),
        None,
        Some(json!({ "username": "ALICE", "password": "secret123" })),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["username"], "alice");
    let second_token = body["token"].as_str().unwrap().to_string();
    assert_ne!(token, second_token);

    let (status, body) = call("GET", &server.url("/api/v1/me"), Some(&second_token), None);
    assert_eq!(status, 200);
    assert_eq!(body["username"], "alice");

    let (status, _) = call("GET", &server.url("/api/v1/me"), None, None);
    assert_eq!(status, 401);
    let (status, _) = call("GET", &server.url("/api/v1/me"), Some("not-a-token"), None);
    assert_eq!(status, 401);

    let (status, _) = call(
        "POST",
        &server.url("/api/v1/logout"),
        Some(&second_token),
        None,
    );
    assert_eq!(status, 200);
    let (status, _) = call("GET", &server.url("/api/v1/me"), Some(&second_token), None);
    assert_eq!(status, 401);
    // The other session is untouched.
    let (status, _) = call("GET", &server.url("/api/v1/me"), Some(&token), None);
    assert_eq!(status, 200);
}

#[test]
fn expired_sessions_are_rejected() {
    let server = TestServer::new();
    let token = register(&server, "alice", "secret123");
    {
        let conn = rusqlite::Connection::open(&server.db_path).unwrap();
        conn.execute("UPDATE sessions SET expires_at = 1", [])
            .unwrap();
    }
    let (status, _) = call("GET", &server.url("/api/v1/me"), Some(&token), None);
    assert_eq!(status, 401);
}

#[test]
fn sync_round_trip_cursor_and_last_write_wins() {
    let server = TestServer::new();
    let token = register(&server, "alice", "secret123");

    let progress = json!([{
        "hash": "book-a",
        "locator": "{\"kind\":\"scroll\",\"ratio\":0.25}",
        "percent": 0.25,
        "updatedAt": 10
    }]);
    let annotations = json!([{
        "id": "ann-1",
        "hash": "book-a",
        "locator": "{\"kind\":\"text\",\"start\":0,\"end\":4,\"percent\":0}",
        "quote": "once",
        "note": "first",
        "createdAt": 10,
        "updatedAt": 10
    }]);

    let (status, body) = sync(&server, &token, 0, progress, annotations);
    assert_eq!(status, 200, "{body}");
    let cursor = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor, 2);
    assert_eq!(body["progress"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"][0]["note"], "first");

    // Nothing new since the cursor.
    let (status, body) = sync(&server, &token, cursor, json!([]), json!([]));
    assert_eq!(status, 200);
    assert_eq!(body["cursor"], cursor);
    assert!(body["progress"].as_array().unwrap().is_empty());
    assert!(body["annotations"].as_array().unwrap().is_empty());

    // Older writes are ignored, and the authoritative stored rows come back so the
    // stale pusher can settle instead of retrying forever.
    let (_, body) = sync(
        &server,
        &token,
        cursor,
        json!([{ "hash": "book-a", "locator": "old", "percent": 0.01, "updatedAt": 5 }]),
        json!([{
            "id": "ann-1", "hash": "book-a", "locator": "old", "quote": "old", "note": "stale",
            "createdAt": 1, "updatedAt": 5
        }]),
    );
    assert_eq!(body["cursor"], cursor);
    assert_eq!(body["progress"].as_array().unwrap().len(), 1);
    assert_eq!(body["progress"][0]["percent"], 0.25);
    assert_eq!(body["progress"][0]["updatedAt"], 10);
    assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"][0]["note"], "first");
    assert_eq!(body["annotations"][0]["updatedAt"], 10);

    let (_, body) = sync(
        &server,
        &token,
        cursor,
        json!([{ "hash": "book-a", "locator": "new", "percent": 0.75, "updatedAt": 20 }]),
        json!([{
            "id": "ann-1", "hash": "book-a", "locator": "new", "quote": "once", "note": "edited",
            "createdAt": 10, "updatedAt": 20
        }]),
    );
    let cursor2 = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor2, 4);
    assert_eq!(body["progress"].as_array().unwrap().len(), 1);
    assert_eq!(body["progress"][0]["percent"], 0.75);
    assert_eq!(body["annotations"][0]["note"], "edited");

    // Tombstones propagate.
    let (_, body) = sync(
        &server,
        &token,
        cursor2,
        json!([]),
        json!([{
            "id": "ann-1", "hash": "book-a", "locator": "new", "quote": "once", "note": "edited",
            "createdAt": 10, "updatedAt": 30, "deletedAt": 30
        }]),
    );
    assert_eq!(body["cursor"], 5);
    assert_eq!(body["annotations"][0]["deletedAt"], 30);

    // A cursor ahead of the server (e.g. server database reset) re-pulls everything.
    let (_, body) = sync(&server, &token, 9999, json!([]), json!([]));
    assert_eq!(body["cursor"], 5);
    assert_eq!(body["progress"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
}

#[test]
fn data_is_isolated_per_account() {
    let server = TestServer::new();
    let alice = register(&server, "alice", "secret123");
    let bob = register(&server, "bob", "secret123");

    let (status, _) = sync(
        &server,
        &alice,
        0,
        json!([{ "hash": "shared-book", "locator": "a", "percent": 0.5, "updatedAt": 10 }]),
        json!([{
            "id": "same-id", "hash": "shared-book", "locator": "a", "quote": "alice quote",
            "note": "alice note", "createdAt": 10, "updatedAt": 10
        }]),
    );
    assert_eq!(status, 200);

    // Bob can use the same hash and even the same annotation id without seeing or touching Alice's data.
    let (status, body) = sync(
        &server,
        &bob,
        0,
        json!([{ "hash": "shared-book", "locator": "b", "percent": 0.9, "updatedAt": 11 }]),
        json!([{
            "id": "same-id", "hash": "shared-book", "locator": "b", "quote": "bob quote",
            "note": "bob note", "createdAt": 11, "updatedAt": 11
        }]),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"][0]["note"], "bob note");

    let (_, alice_view) = sync(&server, &alice, 0, json!([]), json!([]));
    assert_eq!(alice_view["progress"].as_array().unwrap().len(), 1);
    assert_eq!(alice_view["progress"][0]["locator"], "a");
    let alice_anns = alice_view["annotations"].as_array().unwrap();
    assert_eq!(alice_anns.len(), 1);
    assert_eq!(alice_anns[0]["note"], "alice note");

    let (_, bob_view) = sync(&server, &bob, 0, json!([]), json!([]));
    assert_eq!(bob_view["progress"].as_array().unwrap().len(), 1);
    assert_eq!(bob_view["progress"][0]["locator"], "b");
    assert_eq!(bob_view["annotations"][0]["note"], "bob note");
}

#[test]
fn sync_requests_are_validated() {
    let server = TestServer::new();
    let (status, _) = sync(&server, "no-such-token", 0, json!([]), json!([]));
    assert_eq!(status, 401);

    let token = register(&server, "alice", "secret123");
    let sync_url = server.url("/api/v1/sync");

    let (status, _) = call(
        "POST",
        &sync_url,
        Some(&token),
        Some(json!({ "cursor": -1 })),
    );
    assert_eq!(status, 400);

    let (status, _) = sync(
        &server,
        &token,
        0,
        json!([{ "hash": "", "locator": "", "percent": 0.5, "updatedAt": 1 }]),
        json!([]),
    );
    assert_eq!(status, 400);

    let (status, _) = sync(
        &server,
        &token,
        0,
        json!([{ "hash": "book", "locator": "x", "percent": 0.5, "updatedAt": -1 }]),
        json!([]),
    );
    assert_eq!(status, 400);

    let long_note = "x".repeat(20_001);
    let (status, _) = sync(
        &server,
        &token,
        0,
        json!([]),
        json!([{
            "id": "a1", "hash": "book", "locator": "x", "quote": "q", "note": long_note,
            "createdAt": 1, "updatedAt": 1
        }]),
    );
    assert_eq!(status, 400);

    let (status, _) = sync(
        &server,
        &token,
        0,
        json!([]),
        json!([{
            "id": "", "hash": "book", "locator": "x", "quote": "q", "note": "",
            "createdAt": 1, "updatedAt": 1
        }]),
    );
    assert_eq!(status, 400);

    // Bad JSON is a 400, not a crash.
    let response = ureq::post(&sync_url)
        .set("Authorization", &format!("Bearer {token}"))
        .send_string("not json");
    match response {
        Err(ureq::Error::Status(status, _)) => assert_eq!(status, 400),
        other => panic!("expected 400, got {other:?}"),
    }
}

fn put_book(
    server: &TestServer,
    token: &str,
    hash: &str,
    name: &str,
    format: &str,
    bytes: &[u8],
) -> (u16, Value) {
    let encoded_name: String = name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    let request = ureq::put(&server.url(&format!("/api/v1/books/{hash}")))
        .set("Authorization", &format!("Bearer {token}"))
        .set("X-Book-Name", &encoded_name)
        .set("X-Book-Format", format);
    match request.send_bytes(bytes) {
        Ok(response) => (
            response.status(),
            response.into_json::<Value>().unwrap_or(Value::Null),
        ),
        Err(ureq::Error::Status(status, response)) => {
            (status, response.into_json::<Value>().unwrap_or(Value::Null))
        }
        Err(error) => panic!("transport error: {error}"),
    }
}

#[test]
fn books_upload_download_list_are_isolated_and_tombstoned() {
    let server = TestServer::new();
    let alice = register(&server, "alice", "secret123");
    let bob = register(&server, "bob", "secret123");
    let bytes = b"epub-ish bytes for sync";
    let hash = blake3::hash(bytes).to_hex().to_string();

    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&alice), None);
    assert_eq!(body["books"].as_array().unwrap().len(), 0);

    // A wrong hash is rejected and leaves nothing in the listing.
    let (status, _) = put_book(
        &server,
        &alice,
        &"0".repeat(64),
        "Wrong.epub",
        "epub",
        bytes,
    );
    assert_eq!(status, 400);
    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&alice), None);
    assert_eq!(body["books"].as_array().unwrap().len(), 0);

    let (status, body) = put_book(&server, &alice, &hash, "My Book.epub", "epub", bytes);
    assert_eq!(status, 200, "{body}");

    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&alice), None);
    assert_eq!(
        body["books"],
        json!([{
            "hash": hash,
            "name": "My Book.epub",
            "format": "epub",
            "size": bytes.len(),
            "deletedAt": null
        }])
    );

    let response = ureq::get(&server.url(&format!("/api/v1/books/{hash}")))
        .set("Authorization", &format!("Bearer {alice}"))
        .call()
        .unwrap();
    let mut downloaded = Vec::new();
    response.into_reader().read_to_end(&mut downloaded).unwrap();
    assert_eq!(downloaded, bytes);

    // Bob neither sees nor downloads Alice's book, and may store his own copy.
    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&bob), None);
    assert_eq!(body["books"].as_array().unwrap().len(), 0);
    let response = ureq::get(&server.url(&format!("/api/v1/books/{hash}")))
        .set("Authorization", &format!("Bearer {bob}"))
        .call();
    assert!(matches!(response, Err(ureq::Error::Status(404, _))));
    let (status, _) = put_book(&server, &bob, &hash, "Bob.epub", "epub", bytes);
    assert_eq!(status, 200);

    // Deleting creates a tombstone for Alice and removes her file only.
    let (status, _) = call(
        "DELETE",
        &server.url(&format!("/api/v1/books/{hash}")),
        Some(&alice),
        None,
    );
    assert_eq!(status, 200);
    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&alice), None);
    let deleted_at = body["books"][0]["deletedAt"]
        .as_i64()
        .expect("book tombstone timestamp");
    assert!(
        deleted_at > 1_000_000_000_000,
        "book tombstones are millisecond timestamps, got {deleted_at}"
    );
    let response = ureq::get(&server.url(&format!("/api/v1/books/{hash}")))
        .set("Authorization", &format!("Bearer {alice}"))
        .call();
    assert!(matches!(response, Err(ureq::Error::Status(404, _))));
    // Bob's copy is untouched.
    let response = ureq::get(&server.url(&format!("/api/v1/books/{hash}")))
        .set("Authorization", &format!("Bearer {bob}"))
        .call();
    assert!(response.is_ok());

    // Re-uploading resurrects Alice's book.
    let (status, _) = put_book(&server, &alice, &hash, "My Book.epub", "epub", bytes);
    assert_eq!(status, 200);
    let (_, body) = call("GET", &server.url("/api/v1/books"), Some(&alice), None);
    assert!(body["books"][0]["deletedAt"].is_null());

    // Invalid format/name are rejected.
    let (status, _) = put_book(&server, &alice, &hash, "Book.epub", "mobi", bytes);
    assert_eq!(status, 400);
    let (status, _) = put_book(&server, &alice, &hash, "", "epub", bytes);
    assert_eq!(status, 400);
}

#[test]
fn bookmarks_collections_and_memberships_round_trip() {
    let server = TestServer::new();
    let token = register(&server, "alice", "secret123");

    let bookmark = json!([{
        "id": "bookmark-1",
        "hash": "book-a",
        "locator": "{\"kind\":\"epub\",\"cfi\":\"x\"}",
        "label": "Chapter 1",
        "createdAt": 10,
        "updatedAt": 10
    }]);
    let collections = json!([
        { "id": "folder-1", "name": "Fiction", "createdAt": 10, "updatedAt": 10 },
        {
            "id": "folder-2", "name": "Space", "parentId": "folder-1",
            "createdAt": 11, "updatedAt": 11
        }
    ]);
    let collection_books = json!([{
        "collectionId": "folder-2",
        "hash": "book-a",
        "createdAt": 12,
        "updatedAt": 12
    }]);

    let (status, body) = sync_ext(
        &server,
        &token,
        0,
        json!([]),
        json!([]),
        bookmark.clone(),
        collections.clone(),
        collection_books.clone(),
    );
    assert_eq!(status, 200, "{body}");
    let cursor = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor, 4);
    assert_eq!(body["bookmarks"][0]["label"], "Chapter 1");
    assert_eq!(body["bookmarks"][0]["deletedAt"], Value::Null);
    assert_eq!(body["collections"].as_array().unwrap().len(), 2);
    assert_eq!(body["collections"][1]["parentId"], "folder-1");
    assert_eq!(body["collectionBooks"][0]["collectionId"], "folder-2");
    assert_eq!(body["collectionBooks"][0]["hash"], "book-a");

    // Nothing new since the cursor.
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["cursor"], cursor);
    assert!(body["bookmarks"].as_array().unwrap().is_empty());
    assert!(body["collections"].as_array().unwrap().is_empty());
    assert!(body["collectionBooks"].as_array().unwrap().is_empty());

    // Older writes are ignored and the stored rows are echoed back instead.
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        json!([]),
        json!([{
            "id": "bookmark-1", "hash": "book-a", "locator": "{}", "label": "stale",
            "createdAt": 10, "updatedAt": 5
        }]),
        json!([{
            "id": "folder-2", "name": "Stale", "parentId": "folder-1",
            "createdAt": 11, "updatedAt": 5
        }]),
        json!([{
            "collectionId": "folder-2", "hash": "book-a",
            "createdAt": 12, "updatedAt": 5, "deletedAt": 5
        }]),
    );
    assert_eq!(body["cursor"], cursor);
    assert_eq!(body["bookmarks"].as_array().unwrap().len(), 1);
    assert_eq!(body["bookmarks"][0]["label"], "Chapter 1");
    assert_eq!(body["collections"].as_array().unwrap().len(), 1);
    assert_eq!(body["collections"][0]["name"], "Space");
    assert_eq!(body["collections"][0]["updatedAt"], 11);
    assert_eq!(body["collectionBooks"].as_array().unwrap().len(), 1);
    assert_eq!(body["collectionBooks"][0]["deletedAt"], Value::Null);
    assert_eq!(body["collectionBooks"][0]["updatedAt"], 12);

    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        json!([]),
        json!([{
            "id": "bookmark-1", "hash": "book-a", "locator": "{}", "label": "Edited",
            "createdAt": 10, "updatedAt": 20
        }]),
        json!([{
            "id": "folder-2", "name": "Renamed", "parentId": "folder-1",
            "createdAt": 11, "updatedAt": 20
        }]),
        json!([{
            "collectionId": "folder-2", "hash": "book-a",
            "createdAt": 12, "updatedAt": 20
        }]),
    );
    let cursor2 = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor2, 7);
    assert_eq!(body["bookmarks"][0]["label"], "Edited");
    assert_eq!(body["collections"][0]["name"], "Renamed");
    assert_eq!(body["collectionBooks"][0]["deletedAt"], Value::Null);

    // Tombstones propagate for all three tables.
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor2,
        json!([]),
        json!([]),
        json!([{
            "id": "bookmark-1", "hash": "book-a", "locator": "{}", "label": "Edited",
            "createdAt": 10, "updatedAt": 30, "deletedAt": 30
        }]),
        json!([{
            "id": "folder-2", "name": "Renamed", "parentId": "folder-1",
            "createdAt": 11, "updatedAt": 30, "deletedAt": 30
        }]),
        json!([{
            "collectionId": "folder-2", "hash": "book-a",
            "createdAt": 12, "updatedAt": 30, "deletedAt": 30
        }]),
    );
    assert_eq!(body["cursor"], 10);
    assert_eq!(body["bookmarks"][0]["deletedAt"], 30);
    assert_eq!(body["collections"][0]["deletedAt"], 30);
    assert_eq!(body["collectionBooks"][0]["deletedAt"], 30);

    // A cursor ahead of the server re-pulls everything.
    let (_, body) = sync_ext(
        &server,
        &token,
        9999,
        json!([]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["cursor"], 10);
    assert_eq!(body["bookmarks"].as_array().unwrap().len(), 1);
    assert_eq!(body["collections"].as_array().unwrap().len(), 2);
    assert_eq!(body["collectionBooks"].as_array().unwrap().len(), 1);
}

#[test]
fn new_sync_tables_are_isolated_per_account() {
    let server = TestServer::new();
    let alice = register(&server, "alice", "secret123");
    let bob = register(&server, "bob", "secret123");
    let bookmarks = json!([{
        "id": "same-id", "hash": "shared-book", "locator": "{}", "label": "alice label",
        "createdAt": 10, "updatedAt": 10
    }]);
    let collections = json!([{
        "id": "same-collection", "name": "Alice shelf", "createdAt": 10, "updatedAt": 10
    }]);
    let collection_books = json!([{
        "collectionId": "same-collection", "hash": "shared-book",
        "createdAt": 10, "updatedAt": 10
    }]);
    let (status, _) = sync_ext(
        &server,
        &alice,
        0,
        json!([]),
        json!([]),
        bookmarks,
        collections,
        collection_books,
    );
    assert_eq!(status, 200);

    let (status, body) = sync_ext(
        &server,
        &bob,
        0,
        json!([]),
        json!([]),
        json!([{
            "id": "same-id", "hash": "shared-book", "locator": "{}", "label": "bob label",
            "createdAt": 11, "updatedAt": 11
        }]),
        json!([{
            "id": "same-collection", "name": "Bob shelf", "createdAt": 11, "updatedAt": 11
        }]),
        json!([{
            "collectionId": "same-collection", "hash": "shared-book",
            "createdAt": 11, "updatedAt": 11
        }]),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["bookmarks"][0]["label"], "bob label");
    assert_eq!(body["collections"][0]["name"], "Bob shelf");

    let (_, alice_view) = sync_ext(
        &server,
        &alice,
        0,
        json!([]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(alice_view["bookmarks"][0]["label"], "alice label");
    assert_eq!(alice_view["collections"][0]["name"], "Alice shelf");

    let (_, bob_view) = sync_ext(
        &server,
        &bob,
        0,
        json!([]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(bob_view["bookmarks"][0]["label"], "bob label");
    assert_eq!(bob_view["collections"][0]["name"], "Bob shelf");
}

#[test]
fn new_sync_rows_are_validated_and_capped() {
    let server = TestServer::new();
    let token = register(&server, "alice", "secret123");
    let empty = json!([]);
    let bad_cases = [
        (
            json!([{ "id": "", "hash": "book", "locator": "{}", "label": "", "createdAt": 1, "updatedAt": 1 }]),
            empty.clone(),
            empty.clone(),
        ),
        (
            json!([{ "id": "b1", "hash": "book", "locator": "{}", "label": "x".repeat(501), "createdAt": 1, "updatedAt": 1 }]),
            empty.clone(),
            empty.clone(),
        ),
        (
            json!([{ "id": "b1", "hash": "book", "locator": "{}", "label": "ok", "createdAt": -1, "updatedAt": 1 }]),
            empty.clone(),
            empty.clone(),
        ),
        (
            empty.clone(),
            json!([{ "id": "c1", "name": "   ", "createdAt": 1, "updatedAt": 1 }]),
            empty.clone(),
        ),
        (
            empty.clone(),
            json!([{ "id": "c1", "name": "x".repeat(201), "createdAt": 1, "updatedAt": 1 }]),
            empty.clone(),
        ),
        (
            empty.clone(),
            json!([{ "id": "c1", "name": "ok", "parentId": "c1", "createdAt": 1, "updatedAt": 1 }]),
            empty.clone(),
        ),
        (
            empty.clone(),
            empty.clone(),
            json!([{ "collectionId": "", "hash": "book", "createdAt": 1, "updatedAt": 1 }]),
        ),
    ];
    for (bookmarks, collections, collection_books) in bad_cases {
        let (status, body) = sync_ext(
            &server,
            &token,
            0,
            empty.clone(),
            empty.clone(),
            bookmarks,
            collections,
            collection_books,
        );
        assert_eq!(status, 400, "{body}");
    }

    // The row cap applies across all row types combined.
    let many_bookmarks = Value::Array(
        (0..3_001)
            .map(|index| {
                json!({
                    "id": format!("b{index}"),
                    "hash": "book",
                    "locator": "{}",
                    "label": "",
                    "createdAt": 1,
                    "updatedAt": 1
                })
            })
            .collect(),
    );
    let two_thousand_progress_rows = Value::Array(
        (0..2_000)
            .map(|index| {
                json!({
                    "hash": format!("h{index}"),
                    "locator": "{}",
                    "percent": 0.5,
                    "updatedAt": 1
                })
            })
            .collect(),
    );
    let (status, body) = sync_ext(
        &server,
        &token,
        0,
        two_thousand_progress_rows,
        json!([]),
        many_bookmarks,
        json!([]),
        json!([]),
    );
    assert_eq!(status, 400, "{body}");
}

#[test]
fn strict_newer_wins_and_rejected_pushes_echo_stored_rows() {
    let server = TestServer::new();
    let token = register(&server, "alice", "secret123");

    // Device A's rows at t=200.
    let (status, body) = sync_ext(
        &server,
        &token,
        0,
        json!([{ "hash": "book-a", "locator": "a", "percent": 0.8, "updatedAt": 200 }]),
        json!([{
            "id": "ann-1", "hash": "book-a", "locator": "{}", "quote": "q", "note": "A note",
            "createdAt": 200, "updatedAt": 200
        }]),
        json!([{
            "id": "bm-1", "hash": "book-a", "locator": "{}", "label": "A mark",
            "createdAt": 200, "updatedAt": 200
        }]),
        json!([{ "id": "c1", "name": "A shelf", "createdAt": 200, "updatedAt": 200 }]),
        json!([{
            "collectionId": "c1", "hash": "book-a", "createdAt": 200, "updatedAt": 200
        }]),
    );
    assert_eq!(status, 200, "{body}");
    let cursor = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor, 5);

    // Device B pushes older rows (t=100) and equal-timestamp differing rows (t=200):
    // all are rejected and every stored row is echoed back.
    for stale_at in [100, 200] {
        let (status, body) = sync_ext(
            &server,
            &token,
            0,
            json!([{ "hash": "book-a", "locator": "b", "percent": 0.2, "updatedAt": stale_at }]),
            json!([{
                "id": "ann-1", "hash": "book-a", "locator": "{}", "quote": "q", "note": "B note",
                "createdAt": 200, "updatedAt": stale_at
            }]),
            json!([{
                "id": "bm-1", "hash": "book-a", "locator": "{}", "label": "B mark",
                "createdAt": 200, "updatedAt": stale_at
            }]),
            json!([{ "id": "c1", "name": "B shelf", "createdAt": 200, "updatedAt": stale_at }]),
            json!([{
                "collectionId": "c1", "hash": "book-a", "createdAt": 200, "updatedAt": stale_at,
                "deletedAt": stale_at
            }]),
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            body["cursor"], cursor,
            "rejected rows do not advance the cursor"
        );
        assert_eq!(body["progress"].as_array().unwrap().len(), 1);
        assert_eq!(body["progress"][0]["locator"], "a");
        assert_eq!(body["progress"][0]["updatedAt"], 200);
        assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
        assert_eq!(body["annotations"][0]["note"], "A note");
        assert_eq!(body["bookmarks"].as_array().unwrap().len(), 1);
        assert_eq!(body["bookmarks"][0]["label"], "A mark");
        assert_eq!(body["collections"].as_array().unwrap().len(), 1);
        assert_eq!(body["collections"][0]["name"], "A shelf");
        assert_eq!(body["collectionBooks"].as_array().unwrap().len(), 1);
        assert_eq!(body["collectionBooks"][0]["deletedAt"], Value::Null);
        assert_eq!(body["collectionBooks"][0]["updatedAt"], 200);
    }

    // A cursor already past the rows still gets them echoed on rejection.
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([{ "hash": "book-a", "locator": "stale", "percent": 0.1, "updatedAt": 150 }]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["cursor"], cursor);
    assert_eq!(body["progress"].as_array().unwrap().len(), 1);
    assert_eq!(body["progress"][0]["locator"], "a");

    // A newer tombstone wins; a non-tombstone must be strictly newer to resurrect it.
    let annotation_tombstone = json!([{
        "id": "ann-1", "hash": "book-a", "locator": "{}", "quote": "q", "note": "A note",
        "createdAt": 200, "updatedAt": 300, "deletedAt": 300
    }]);
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        annotation_tombstone.clone(),
        json!([]),
        json!([]),
        json!([]),
    );
    let cursor = body["cursor"].as_i64().unwrap();
    assert_eq!(cursor, 6);
    assert_eq!(body["annotations"][0]["deletedAt"], 300);

    let stale_resurrect = json!([{
        "id": "ann-1", "hash": "book-a", "locator": "{}", "quote": "q", "note": "B back",
        "createdAt": 200, "updatedAt": 250
    }]);
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        stale_resurrect,
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["cursor"], cursor);
    assert_eq!(body["annotations"].as_array().unwrap().len(), 1);
    assert_eq!(body["annotations"][0]["deletedAt"], 300);
    assert_eq!(body["annotations"][0]["note"], "A note");

    let newer_resurrect = json!([{
        "id": "ann-1", "hash": "book-a", "locator": "{}", "quote": "q", "note": "B back",
        "createdAt": 200, "updatedAt": 400
    }]);
    let (_, body) = sync_ext(
        &server,
        &token,
        cursor,
        json!([]),
        newer_resurrect,
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["cursor"], 7);
    assert_eq!(body["annotations"][0]["deletedAt"], Value::Null);
    assert_eq!(body["annotations"][0]["note"], "B back");

    // Rejected pushes left the stored rows untouched.
    let (_, body) = sync_ext(
        &server,
        &token,
        9999,
        json!([]),
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );
    assert_eq!(body["progress"][0]["locator"], "a");
    assert_eq!(body["bookmarks"][0]["label"], "A mark");
    assert_eq!(body["collections"][0]["name"], "A shelf");
    assert_eq!(body["collectionBooks"][0]["deletedAt"], Value::Null);
}
