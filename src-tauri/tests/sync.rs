use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spectacles_lib::import::{import_files, list_library, save_book_text};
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

fn book_store(dir: &TempDir) -> PathBuf {
    dir.path().join("app-books")
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

#[test]
fn progress_annotations_and_books_sync_between_two_devices() {
    let server = TestServer::new();
    let (dir_a, db_a, hash) = device(b"# Notes\nhello sync world\n");
    let (dir_b, db_b, _hash_b) = device(b"# Notes\nhello sync world\n");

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
    assert!(
        sync::sync_now(&db_a, &book_store(&dir_a))
            .unwrap_err()
            .contains("not set up")
    );

    let info = sync::register(&db_a, &server.url, "alice", "secret123").unwrap();
    assert!(info.configured);
    assert_eq!(info.username, "alice");
    assert_eq!(info.pending, 2);

    let summary = sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();
    assert_eq!(summary.pushed, 2);
    assert_eq!(summary.pulled, 0);
    assert_eq!(summary.pending, 0);
    assert_eq!(summary.books_uploaded, 1);
    assert_eq!(summary.books_downloaded, 0);

    // Device B signs in to the same account and pulls everything.
    let info = sync::login(&db_b, &server.url, "alice", "secret123").unwrap();
    assert!(info.configured);
    assert_eq!(info.username, "alice");
    assert_eq!(info.pending, 0);
    let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 2);
    assert_eq!(summary.pending, 0);
    assert_eq!(summary.books_uploaded, 0);
    assert_eq!(summary.books_downloaded, 0, "device B already has the book");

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

        let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
        assert_eq!(summary.pushed, 2);
        assert_eq!(summary.pulled, 0);
        assert_eq!(summary.pending, 0);

        // A pulls B's newer writes.
        let summary = sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();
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
        let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
        assert_eq!(summary.pushed, 1);
        assert_eq!(summary.pending, 0);
        let summary = sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();
        assert_eq!(summary.pulled, 1);
        let store = LibraryStore::open(&db_a).unwrap();
        assert!(store.list_annotations(&hash).unwrap().is_empty());
        assert_eq!(store.pending_sync_count().unwrap(), 0);
    }

    // Signing out keeps local data and stops syncing.
    let info = sync::logout(&db_b).unwrap();
    assert!(!info.configured);
    assert!(
        sync::sync_now(&db_b, &book_store(&dir_b))
            .unwrap_err()
            .contains("not set up")
    );
    let store = LibraryStore::open(&db_b).unwrap();
    assert!(store.get_progress(&hash).unwrap().is_some());
}

#[test]
fn bookmarks_and_collections_sync_between_two_devices() {
    let server = TestServer::new();
    let (dir_a, db_a, hash) = device(b"# Notes\nbookmarks and shelves\n");
    let (dir_b, db_b, _hash_b) = device(b"# Notes\nbookmarks and shelves\n");

    let (bookmark_id, fiction_id, subfolder_id) = {
        let mut store = LibraryStore::open(&db_a).unwrap();
        let bookmark = store
            .add_bookmark(&hash, r#"{"kind":"text","offset":8}"#, "Start", 100)
            .unwrap();
        let fiction = store.create_collection("Fiction", None, 100).unwrap();
        let subfolder = store
            .create_collection("Space", Some(fiction.id.clone()), 101)
            .unwrap();
        store
            .add_book_to_collection(&subfolder.id, &hash, 102)
            .unwrap();
        (bookmark.id, fiction.id, subfolder.id)
    };
    assert_eq!(sync::status(&db_a).unwrap().pending, 4);

    sync::register(&db_a, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();
    assert_eq!(summary.pushed, 4);
    assert_eq!(summary.pulled, 0);
    assert_eq!(summary.pending, 0);
    assert_eq!(summary.books_uploaded, 1);

    sync::login(&db_b, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 4);
    assert_eq!(summary.pending, 0);
    assert_eq!(summary.books_downloaded, 0);
    {
        let store = LibraryStore::open(&db_b).unwrap();
        let bookmarks = store.list_bookmarks(&hash).unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].id, bookmark_id);
        assert_eq!(bookmarks[0].label, "Start");
        assert_eq!(bookmarks[0].locator, r#"{"kind":"text","offset":8}"#);
        let collections = store.list_collections().unwrap();
        assert_eq!(collections.len(), 2);
        let fiction = collections
            .iter()
            .find(|collection| collection.id == fiction_id)
            .expect("parent folder");
        assert_eq!(fiction.name, "Fiction");
        assert_eq!(fiction.parent_id, None);
        let subfolder = collections
            .iter()
            .find(|collection| collection.id == subfolder_id)
            .expect("subfolder");
        assert_eq!(subfolder.name, "Space");
        assert_eq!(subfolder.parent_id.as_deref(), Some(fiction_id.as_str()));
        let memberships = store.list_collection_books().unwrap();
        assert_eq!(memberships.len(), 1);
        assert_eq!(memberships[0].collection_id, subfolder_id);
        assert_eq!(memberships[0].hash, hash);
    }

    // Device B deletes the bookmark, removes the membership and deletes the folder
    // (recursively tombstoning the subfolder).
    {
        let mut store = LibraryStore::open(&db_b).unwrap();
        assert!(store.delete_bookmark(&bookmark_id, 200).unwrap());
        assert!(
            store
                .remove_book_from_collection(&subfolder_id, &hash, 200)
                .unwrap()
        );
        assert!(store.delete_collection(&fiction_id, 200).unwrap());
    }
    let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
    assert_eq!(summary.pushed, 4);
    assert_eq!(summary.pulled, 0);
    assert_eq!(summary.pending, 0);

    // Device A pulls the tombstones.
    let summary = sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 4);
    assert_eq!(summary.pending, 0);
    let store = LibraryStore::open(&db_a).unwrap();
    assert!(store.list_bookmarks(&hash).unwrap().is_empty());
    assert!(store.list_collections().unwrap().is_empty());
    assert!(store.list_collection_books().unwrap().is_empty());
    assert_eq!(store.pending_sync_count().unwrap(), 0);
}

#[test]
fn accounts_are_isolated_on_the_same_server() {
    let server = TestServer::new();
    let (dir_a, db_a, hash) = device(b"# Notes\nshared book\n");
    let (dir_b, db_b, _) = device(b"# Notes\nshared book\n");

    sync::register(&db_a, &server.url, "alice", "secret123").unwrap();
    LibraryStore::open(&db_a)
        .unwrap()
        .add_annotation(&hash, "{}", "alice quote", "alice note", 10)
        .unwrap();
    sync::sync_now(&db_a, &book_store(&dir_a)).unwrap();

    // Bob registers on the same server and pulls nothing from Alice.
    let info = sync::register(&db_b, &server.url, "bob", "secret123").unwrap();
    assert_eq!(info.username, "bob");
    let summary = sync::sync_now(&db_b, &book_store(&dir_b)).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 0);
    assert_eq!(summary.books_downloaded, 0);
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
fn empty_library_downloads_books_and_pulls_progress_and_annotations() {
    let server = TestServer::new();
    let (dir_laptop, db_laptop, hash) = device(b"# Notes\nshared book\n");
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
    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(summary.books_uploaded, 1);

    // A fresh phone with no library signs in and syncs: the book is downloaded
    // automatically, then progress and annotations are pulled for it.
    let phone_dir = tempfile::tempdir().unwrap();
    let db_phone = phone_dir.path().join("library.db");
    let phone_books = book_store(&phone_dir);
    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_phone, &phone_books).unwrap();
    assert_eq!(summary.pushed, 0);
    assert_eq!(summary.pulled, 2);
    assert_eq!(summary.books_downloaded, 1);
    assert_eq!(summary.pending, 0);

    let phone_books_list = list_library(&db_phone).unwrap();
    assert_eq!(phone_books_list.len(), 1);
    assert_eq!(phone_books_list[0].hash, hash);
    let downloaded_path = PathBuf::from(&phone_books_list[0].path);
    assert!(downloaded_path.is_file(), "downloaded book file exists");
    assert_eq!(
        downloaded_path.file_name().unwrap().to_string_lossy(),
        "notes.md"
    );
    assert_eq!(
        fs::read(&downloaded_path).unwrap(),
        b"# Notes\nshared book\n"
    );
    let store = LibraryStore::open(&db_phone).unwrap();
    assert!((store.get_progress(&hash).unwrap().unwrap().percent - 0.6).abs() < 1e-9);
    assert_eq!(store.list_annotations(&hash).unwrap().len(), 1);
}

#[test]
fn progress_for_a_book_the_device_does_not_have_is_skipped_without_fk_error() {
    let server = TestServer::new();
    let (dir_laptop, db_laptop, hash) = device(b"# Notes\nonly on laptop\n");
    // The laptop's stored file disappears (so the book is never uploaded), but its
    // progress and annotation still reach the server.
    let book_path = PathBuf::from(&list_library(&db_laptop).unwrap()[0].path);
    fs::remove_file(&book_path).unwrap();
    sync::register(&db_laptop, &server.url, "alice", "secret123").unwrap();
    {
        let mut store = LibraryStore::open(&db_laptop).unwrap();
        store
            .save_progress(&hash, r#"{"kind":"scroll","ratio":0.9}"#, 0.9, 100)
            .unwrap();
        store
            .add_annotation(&hash, "{}", "orphan annotation", "note", 100)
            .unwrap();
    }
    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(summary.books_uploaded, 0);

    let phone_dir = tempfile::tempdir().unwrap();
    let db_phone = phone_dir.path().join("library.db");
    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_phone, &book_store(&phone_dir)).unwrap();
    assert_eq!(summary.pulled, 2);
    assert_eq!(summary.books_downloaded, 0);
    let store = LibraryStore::open(&db_phone).unwrap();
    assert!(store.list_progress().unwrap().is_empty());
    assert_eq!(store.list_annotations(&hash).unwrap().len(), 1);
}

#[test]
fn removing_a_book_propagates_as_a_tombstone_and_does_not_reupload() {
    let server = TestServer::new();
    let (dir_laptop, db_laptop, hash) = device(b"# Notes\nshared book\n");
    let (dir_phone, db_phone, _) = device(b"# Notes\nshared book\n");
    sync::register(&db_laptop, &server.url, "alice", "secret123").unwrap();
    LibraryStore::open(&db_laptop)
        .unwrap()
        .add_annotation(&hash, "{}", "kept note", "note", 10)
        .unwrap();
    sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();

    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();

    // Phone removes the book; the deletion syncs to the server and laptop.
    let removed_at = now_unix() + 10;
    assert!(
        LibraryStore::open(&db_phone)
            .unwrap()
            .remove_book(&hash, removed_at)
            .unwrap()
    );
    let summary = sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();
    assert_eq!(summary.books_removed, 0, "phone removed it locally already");
    assert_eq!(summary.pending, 0, "tombstone was pushed");

    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(summary.books_removed, 1);
    assert!(list_library(&db_laptop).unwrap().is_empty());
    let store = LibraryStore::open(&db_laptop).unwrap();
    assert!(store.get_progress(&hash).unwrap().is_none());
    assert_eq!(store.list_annotations(&hash).unwrap().len(), 1);

    // A second sync on the laptop does not resurrect the book.
    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(summary.books_uploaded, 0);
    assert!(list_library(&db_laptop).unwrap().is_empty());
}

#[test]
fn editing_a_markdown_book_replaces_the_old_hash_on_other_devices() {
    let server = TestServer::new();
    let (dir_laptop, db_laptop, old_hash) = device(b"# Notes\noriginal text\n");
    let (dir_phone, db_phone, phone_hash) = device(b"# Notes\noriginal text\n");
    assert_eq!(phone_hash, old_hash);

    sync::register(&db_laptop, &server.url, "alice", "secret123").unwrap();
    {
        let mut store = LibraryStore::open(&db_laptop).unwrap();
        store
            .save_progress(&old_hash, r#"{"kind":"scroll","ratio":0.4}"#, 0.4, 100)
            .unwrap();
        store
            .add_annotation(&old_hash, "{}", "original text", "laptop note", 100)
            .unwrap();
    }
    assert_eq!(
        sync::sync_now(&db_laptop, &book_store(&dir_laptop))
            .unwrap()
            .books_uploaded,
        1
    );

    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();
    assert_eq!(summary.pulled, 2);
    assert_eq!(summary.pending, 0);
    assert_eq!(list_library(&db_phone).unwrap()[0].hash, old_hash);

    // Laptop edits the markdown: same file path, new content hash, old hash tombstoned.
    let edited = "# Notes\nedited body\n";
    let new_hash = save_book_text(&db_laptop, &old_hash, edited).unwrap();
    assert_ne!(new_hash, old_hash);
    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(summary.pending, 0);

    let summary = sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();
    assert_eq!(summary.books_removed, 1);
    assert_eq!(summary.books_downloaded, 1);
    assert_eq!(summary.pending, 0);

    let books = list_library(&db_phone).unwrap();
    assert_eq!(books.len(), 1, "old hash removed, new hash present");
    assert_eq!(books[0].hash, new_hash);
    assert_eq!(fs::read_to_string(&books[0].path).unwrap(), edited);
    let store = LibraryStore::open(&db_phone).unwrap();
    assert!(store.get_book(&old_hash).unwrap().is_none());
    assert!(store.get_progress(&old_hash).unwrap().is_none());
    let progress = store
        .get_progress(&new_hash)
        .unwrap()
        .expect("progress moved to the new hash");
    assert!((progress.percent - 0.4).abs() < 1e-9);
    assert_eq!(progress.locator, r#"{"kind":"scroll","ratio":0.4}"#);
    assert!(store.list_annotations(&old_hash).unwrap().is_empty());
    let annotations = store.list_annotations(&new_hash).unwrap();
    assert_eq!(annotations.len(), 1);
    assert_eq!(annotations[0].quote, "original text");
    assert_eq!(annotations[0].note, "laptop note");
    assert_eq!(store.pending_sync_count().unwrap(), 0);
}

#[test]
fn rekeying_to_a_previously_removed_hash_resurrects_it_on_sync() {
    let server = TestServer::new();
    let edited = "# Notes\nedited body\n";

    // The server already has a tombstone for the edited content: a device uploaded
    // it and later removed it.
    let (dir_seed, db_seed, edited_hash) = device(edited.as_bytes());
    sync::register(&db_seed, &server.url, "alice", "secret123").unwrap();
    assert_eq!(
        sync::sync_now(&db_seed, &book_store(&dir_seed))
            .unwrap()
            .books_uploaded,
        1
    );
    LibraryStore::open(&db_seed)
        .unwrap()
        .remove_book(&edited_hash, now_unix())
        .unwrap();
    sync::sync_now(&db_seed, &book_store(&dir_seed)).unwrap();
    let seeded_at = now_unix();

    let original = "# Notes\noriginal text\n";
    let (dir_laptop, db_laptop, old_hash) = device(original.as_bytes());
    let (dir_phone, db_phone, phone_hash) = device(original.as_bytes());
    assert_eq!(phone_hash, old_hash);
    // The original book predates the remote tombstone for the edited hash.
    for db in [&db_laptop, &db_phone] {
        rusqlite::Connection::open(db)
            .unwrap()
            .execute(
                "UPDATE books SET added_at = 100 WHERE hash = ?1",
                [old_hash.as_str()],
            )
            .unwrap();
    }

    sync::login(&db_laptop, &server.url, "alice", "secret123").unwrap();
    {
        let mut store = LibraryStore::open(&db_laptop).unwrap();
        store
            .save_progress(&old_hash, r#"{"kind":"scroll","ratio":0.4}"#, 0.4, 100)
            .unwrap();
        store
            .add_annotation(&old_hash, "{}", "original text", "laptop note", 100)
            .unwrap();
    }
    assert_eq!(
        sync::sync_now(&db_laptop, &book_store(&dir_laptop))
            .unwrap()
            .books_uploaded,
        1
    );
    sync::login(&db_phone, &server.url, "alice", "secret123").unwrap();
    let summary = sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();
    assert_eq!(summary.pulled, 2);
    assert_eq!(list_library(&db_phone).unwrap()[0].hash, old_hash);

    // Re-key after the tombstone's second so the edited book counts as newly added.
    while now_unix() <= seeded_at {
        std::thread::sleep(Duration::from_millis(50));
    }
    let new_hash = save_book_text(&db_laptop, &old_hash, edited).unwrap();
    assert_eq!(new_hash, edited_hash);

    let summary = sync::sync_now(&db_laptop, &book_store(&dir_laptop)).unwrap();
    assert_eq!(
        summary.books_uploaded, 1,
        "laptop resurrects the edited book"
    );
    assert_eq!(summary.books_removed, 0);
    assert_eq!(summary.pending, 0);
    let books = list_library(&db_laptop).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].hash, new_hash);

    let summary = sync::sync_now(&db_phone, &book_store(&dir_phone)).unwrap();
    assert_eq!(summary.books_removed, 1);
    assert_eq!(summary.books_downloaded, 1);
    assert_eq!(summary.pending, 0);
    let books = list_library(&db_phone).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].hash, new_hash);
    assert_eq!(fs::read_to_string(&books[0].path).unwrap(), edited);
    let store = LibraryStore::open(&db_phone).unwrap();
    assert!(store.get_book(&old_hash).unwrap().is_none());
    assert_eq!(
        store
            .get_progress(&new_hash)
            .unwrap()
            .expect("progress moved")
            .percent,
        0.4
    );
    assert_eq!(
        store.list_annotations(&new_hash).unwrap()[0].note,
        "laptop note"
    );
}
