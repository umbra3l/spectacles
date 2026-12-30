use std::fs;
use std::path::Path;

use spectacles_lib::import::{import_directory, import_directory_at, list_library};
use spectacles_lib::library::BookFormat;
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
fn imports_scanned_books_into_the_database() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "novel.epub", b"epub bytes");
    write(&library, "paper.pdf", b"pdf bytes");
    write(&library, "notes/readme.md", b"# notes");
    write(&library, "ignore.jpg", b"not a book");
    let db = dir.path().join("library.db");

    let summary = import_directory_at(&db, &library, 1_234).unwrap();

    assert_eq!(summary.scanned, 3);
    assert_eq!(summary.imported, 3);
    assert_eq!(summary.already_present, 0);
    let books = list_library(&db).unwrap();
    assert_eq!(books.len(), 3);
    assert!(books.iter().any(|b| b.format == BookFormat::Epub));
    assert!(books.iter().any(|b| b.format == BookFormat::Pdf));
    assert!(books.iter().any(|b| b.format == BookFormat::Markdown));
    assert!(books.iter().all(|b| b.added_at == 1_234));
    assert!(books.iter().any(|b| b.path.ends_with("notes/readme.md")));
}

#[test]
fn importing_the_same_directory_twice_adds_nothing() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "novel.epub", b"epub bytes");
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();

    let summary = import_directory_at(&db, &library, 2).unwrap();

    assert_eq!(summary.scanned, 1);
    assert_eq!(summary.imported, 0);
    assert_eq!(summary.already_present, 1);
    assert_eq!(list_library(&db).unwrap().len(), 1);
}

#[test]
fn import_fails_cleanly_for_missing_directory() {
    let dir = temp();
    let db = dir.path().join("library.db");

    let error = import_directory(&db, &dir.path().join("missing")).unwrap_err();

    assert!(error.to_string().contains("not a directory"));
    assert!(
        !db.exists(),
        "database should not be created when scanning fails"
    );
}
