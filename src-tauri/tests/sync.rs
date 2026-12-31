use std::fs;
use std::path::{Path, PathBuf};

use spectacles_lib::import::{import_files, list_library};
use spectacles_lib::store::LibraryStore;
use spectacles_lib::sync;
use spectacles_sync::{Config, start};
use tempfile::TempDir;

struct TestServer {
    _dir: TempDir,
    url: String,
}

impl TestServer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::new(dir.path().join("sync.db"));
        config.port = 0;
        let running = start(config).unwrap();
        let url = format!("http://{}", running.addr);
        Self { _dir: dir, url }
    }
}

fn write_book(directory: &Path, bytes: &[u8]) -> PathBuf {
    let books = directory.join("books");
    fs::create_dir_all(&books).unwrap();
    let path = books.join("notes.md");
    fs::write(&path, bytes).unwrap();
    path
}

fn device(book: &[u8]) -> (TempDir, PathBuf, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = write_book(dir.path(), book);
    let db = dir.path().join("library.db");
    import_files(&db, &[path]).unwrap();
    let hash = list_library(&db).unwrap()[0].hash.clone();
    (dir, db, hash)
}

#[test]
fn progress_and_annotations_sync_between_two_devices() {
    let server = TestServer::new();
    let (dir_a, db_a, hash) = device(b"# Notes\nhello sync world\n");
    let (_dir_b, db_b, _hash_b) = device(b"# Notes\nhello sync world\n");

    // Device A has local changes before any account exists.
    {
        let mut store = LibraryStore::open(&db_a).unwrap();
        store
            .save_progress(&hash, r#"{"kind":"scroll","ratio":0.4}"#, 0.4, 100)
            .unwrap();
        store
            .add_annotation(
                &hash,
                r#"{"kind":"text","start":8,"end":24,"percent":0.3}"#,
                "hello sync world",
                "",
                100,
            )
            .unwrap();
    }
    let info = sync::status(&db_a).unwrap();
    assert!(!info.configured);
    assert_eq!(info.pending, 2);
    assert!(sync::sync_now(&db_a).unwrap_err().contains("not set up"));

    let info = sync::register(&db_a, &server.url, "alice", "secret123").unwrap();
    assert!(info.configured);
    assert_eq!(info.username, "alice");
    assert_eq!(info.pending, 2);

    let summary = sync::sync_now(&db_a).unwrap();
    assert_eq!(summary.pushed, 2);
    assert_eq!(summary.pulled, 0);
    assert_eq!(summary.pending, 0);

    // Device B signs in to the same account and pulls everything.
    let info = sync::login(&db_b, &server.url, "alice", "secret123").unwrap();
    assert!(info.configured);
    assert_eq!(info.username, "alice");
    assert_eq!(info.pending, 0);
    let summary = sync::sync_now(&db_b).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 2);
    assert_eq!(summary.pending, 0);

    {
        let store = LibraryStore::open(&db_b).unwrap();
        let progress = store.get_progress(&hash).unwrap().expect("progress pulled");
        assert!((progress.percent - 0.4).abs() < 1e-9);
        assert_eq!(progress.locator, r#"{"kind":"scroll","ratio":0.4}"#);
        let annotations = store.list_annotations(&hash).unwrap();
        assert_eq!(annotations.len(), 1);
        assert_eq!(annotations[0].quote, "hello sync world");
        assert_eq!(annotations[0].note, "");
        assert_eq!(annotations[0].id.len(), 36);

        let annotation_id = annotations[0].id.clone();
        // B advances progress and edits the note, then pushes.
        drop(store);
        let mut store = LibraryStore::open(&db_b).unwrap();
        store
            .save_progress(&hash, r#"{"kind":"scroll","ratio":0.8}"#, 0.8, 200)
            .unwrap();
        let updated = store
            .update_annotation(&annotation_id, "from device B", 200)
            .unwrap()
            .expect("annotation updated");
        assert_eq!(updated.note, "from device B");
        drop(store);

        let summary = sync::sync_now(&db_b).unwrap();
        assert_eq!(summary.pushed, 2);
        assert_eq!(summary.pulled, 0);
        assert_eq!(summary.pending, 0);

        // A pulls B's newer writes.
        let summary = sync::sync_now(&db_a).unwrap();
        assert_eq!(summary.pushed, 0);
        assert_eq!(summary.pulled, 2);
        let store = LibraryStore::open(&db_a).unwrap();
        assert!((store.get_progress(&hash).unwrap().unwrap().percent - 0.8).abs() < 1e-9);
        assert_eq!(
            store.list_annotations(&hash).unwrap()[0].note,
            "from device B"
        );
        drop(store);

        // B deletes the highlight; the tombstone propagates and hides it on A.
        LibraryStore::open(&db_b)
            .unwrap()
            .delete_annotation(&annotation_id, 300)
            .unwrap();
        let summary = sync::sync_now(&db_b).unwrap();
        assert_eq!(summary.pushed, 1);
        assert_eq!(summary.pending, 0);
        let summary = sync::sync_now(&db_a).unwrap();
        assert_eq!(summary.pulled, 1);
        let store = LibraryStore::open(&db_a).unwrap();
        assert!(store.list_annotations(&hash).unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 0);
        drop(store);
    }

    // Signing out keeps local data and stops syncing.
    let info = sync::logout(&db_b).unwrap();
    assert!(!info.configured);
    assert!(sync::sync_now(&db_b).unwrap_err().contains("not set up"));
    let store = LibraryStore::open(&db_b).unwrap();
    assert!(store.get_progress(&hash).unwrap().is_some());
    drop(dir_a);
}

#[test]
fn accounts_are_isolated_on_the_same_server() {
    let server = TestServer::new();
    let (_dir_a, db_a, hash) = device(b"# Notes\nshared book\n");
    let (_dir_b, db_b, _) = device(b"# Notes\nshared book\n");

    sync::register(&db_a, &server.url, "alice", "secret123").unwrap();
    LibraryStore::open(&db_a)
        .unwrap()
        .add_annotation(&hash, "{}", "alice quote", "alice note", 10)
        .unwrap();
    sync::sync_now(&db_a).unwrap();

    // Bob registers on the same server and pulls nothing from Alice.
    let info = sync::register(&db_b, &server.url, "bob", "secret123").unwrap();
    assert_eq!(info.username, "bob");
    let summary = sync::sync_now(&db_b).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 0);
    let store = LibraryStore::open(&db_b).unwrap();
    assert!(store.list_annotations(&hash).unwrap().is_empty());
    assert!(store.get_progress(&hash).unwrap().is_none());
    drop(store);

    // Wrong password is rejected and leaves the device's sync state untouched.
    let wrong = sync::login(&db_a, &server.url, "alice", "wrong-password").unwrap_err();
    assert!(wrong.contains("invalid username or password"), "{wrong}");
    assert!(sync::status(&db_a).unwrap().configured);

    // Server-side validation errors come through as readable messages.
    let bad = sync::register(&db_b, &server.url, "x", "secret123").unwrap_err();
    assert!(bad.contains("3 to 32"), "{bad}");
}

#[test]
fn empty_library_can_sign_in_and_sync_without_foreign_key_errors() {
    let server = TestServer::new();
    let (_dir_laptop, db_laptop, hash) = device(b"# Notes\nshared book\n");
    sync::register(&db_laptop, &server.url, "alice", "secret123").unwrap();
    {
        let mut store = LibraryStore::open(&db_laptop).unwrap();
        store
            .save_progress(&hash, r#"{"kind":"scroll","ratio":0.6}"#, 0.6, 100)
            .unwrap();
        store
            .add_annotation(&hash, "{}", "from laptop", "note", 100)
            .unwrap();
    }
    sync::sync_now(&db_laptop).unwrap();

    // A fresh phone with no books signs in and syncs: progress is skipped (book not
    // imported yet), annotations merge, and nothing errors.
    let phone_dir = tempfile::tempdir().unwrap();
    let db_phone = phone_dir.path().join("library.db");
    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_phone).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 2, "server sent progress + annotation");
    {
        let store = LibraryStore::open(&db_phone).unwrap();
        assert!(store.list_progress().unwrap().is_empty());
        assert_eq!(store.list_annotations(&hash).unwrap().len(), 1);
    }

    // Importing the same book later resets the cursor; the next sync pulls progress.
    let block_dir = tempfile::tempdir().unwrap();
    let path = write_book(block_dir.path(), b"# Notes\nshared book\n");
    import_files(&db_phone, &[path]).unwrap();
    let summary = sync::sync_now(&db_phone).unwrap();
    assert_eq!(
        summary.pulled, 2,
        "cursor reset re-pulls progress + annotation"
    );
    let store = LibraryStore::open(&db_phone).unwrap();
    assert!((store.get_progress(&hash).unwrap().unwrap().percent - 0.6).abs() < 1e-9);
    assert_eq!(store.list_annotations(&hash).unwrap().len(), 1);
}
