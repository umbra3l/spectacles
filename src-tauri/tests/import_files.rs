use std::fs;
use std::path::Path;

use spectacles_lib::import::{import_files, import_files_at, list_library, remove_book};
use spectacles_lib::library::BookFormat;
use spectacles_lib::store::LibraryStore;
use tempfile::TempDir;

fn temp() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn imports_only_the_selected_files() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "keep.epub", b"epub");
    write(&library, "skip.pdf", b"pdf-skip");
    write(&library, "notes.md", b"# notes");
    write(&library, "cover.jpg", b"img");
    let db = dir.path().join("library.db");

    let picked = vec![
        library.join("keep.epub"),
        library.join("notes.md"),
        library.join("cover.jpg"),
        library.join("missing.txt"),
    ];
    let summary = import_files_at(&db, &picked, 42).unwrap();

    assert_eq!(summary.scanned, 2);
    assert_eq!(summary.imported, 2);
    assert_eq!(summary.already_present, 0);
    let books = list_library(&db).unwrap();
    assert_eq!(books.len(), 2);
    assert_eq!(
        books
            .iter()
            .filter(|b| b.format == BookFormat::Epub)
            .count(),
        1
    );
    assert_eq!(
        books
            .iter()
            .filter(|b| b.format == BookFormat::Markdown)
            .count(),
        1
    );
    assert!(books.iter().all(|b| b.added_at == 42));
    assert!(!books.iter().any(|b| b.path.ends_with("skip.pdf")));

    let again = import_files_at(&db, &picked, 43).unwrap();
    assert_eq!(again.imported, 0);
    assert_eq!(again.already_present, 2);
    assert_eq!(list_library(&db).unwrap().len(), 2);
}

#[test]
fn remove_book_drops_the_entry_and_progress_but_keeps_the_file() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "keep.txt", b"keep");
    write(&library, "drop.md", b"# drop");
    let db = dir.path().join("library.db");
    import_files(&db, &[library.join("keep.txt"), library.join("drop.md")]).unwrap();
    let drop = list_library(&db)
        .unwrap()
        .into_iter()
        .find(|b| b.path.ends_with("drop.md"))
        .unwrap();
    LibraryStore::open(&db)
        .unwrap()
        .save_progress(&drop.hash, "{}", 0.5, 10)
        .unwrap();

    assert!(remove_book(&db, &drop.hash).unwrap());

    let books = list_library(&db).unwrap();
    assert_eq!(books.len(), 1);
    assert!(books[0].path.ends_with("keep.txt"));
    assert!(
        library.join("drop.md").exists(),
        "file on disk must be left alone"
    );
    assert!(
        LibraryStore::open(&db)
            .unwrap()
            .get_progress(&drop.hash)
            .unwrap()
            .is_none()
    );
    assert!(!remove_book(&db, &drop.hash).unwrap());
    assert!(
        remove_book(&db, "not-a-hash")
            .unwrap_err()
            .contains("invalid book hash")
    );
}
