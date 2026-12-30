use std::fs;
use std::path::Path;

use spectacles_lib::import::{
    import_directory_at, list_library, read_book_bytes, read_book_text, save_book_text,
};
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
fn reads_markdown_and_text_books() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "notes.md", b"# Title\n\nBody text.");
    write(&library, "plain.txt", b"just text");
    write(&library, "paper.pdf", b"%PDF-1.4 fake");
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();
    let books = list_library(&db).unwrap();
    let md = books.iter().find(|b| b.path.ends_with("notes.md")).unwrap();
    let txt = books
        .iter()
        .find(|b| b.path.ends_with("plain.txt"))
        .unwrap();
    let pdf = books
        .iter()
        .find(|b| b.path.ends_with("paper.pdf"))
        .unwrap();

    assert_eq!(
        read_book_text(&db, &md.hash).unwrap(),
        "# Title\n\nBody text."
    );
    assert_eq!(read_book_text(&db, &txt.hash).unwrap(), "just text");
    assert!(read_book_text(&db, &pdf.hash).is_err());
    assert!(read_book_text(&db, &"0".repeat(64)).is_err());
    assert!(read_book_text(&db, "not-a-hash").is_err());
}

#[test]
fn invalid_utf8_text_is_read_lossily() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "raw.txt", &[b'f', b'o', 0xff, b'o']);
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();
    let book = &list_library(&db).unwrap()[0];

    let text = read_book_text(&db, &book.hash).unwrap();

    assert!(text.starts_with("fo"));
    assert!(text.ends_with('o'));
    assert!(text.contains('\u{FFFD}'));
}

#[test]
fn reads_pdf_and_epub_bytes() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "paper.pdf", b"%PDF-1.4 bytes");
    write(&library, "book.epub", b"PK\x03\x04 epub bytes");
    write(&library, "notes.md", b"# text");
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();
    let books = list_library(&db).unwrap();
    let pdf = books
        .iter()
        .find(|b| b.path.ends_with("paper.pdf"))
        .unwrap();
    let epub = books
        .iter()
        .find(|b| b.path.ends_with("book.epub"))
        .unwrap();
    let md = books.iter().find(|b| b.path.ends_with("notes.md")).unwrap();

    assert_eq!(read_book_bytes(&db, &pdf.hash).unwrap(), b"%PDF-1.4 bytes");
    assert_eq!(
        read_book_bytes(&db, &epub.hash).unwrap(),
        b"PK\x03\x04 epub bytes"
    );
    assert!(read_book_bytes(&db, &md.hash).is_err());
    assert!(read_book_bytes(&db, &"f".repeat(64)).is_err());
    assert!(read_book_bytes(&db, "not-a-hash").is_err());
}

#[test]
fn saving_text_rewrites_file_and_rekeys_the_book() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "notes.md", b"# old");
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();
    let old = list_library(&db).unwrap()[0].clone();
    LibraryStore::open(&db)
        .unwrap()
        .save_progress(&old.hash, "{}", 0.5, 2)
        .unwrap();

    let new_hash = save_book_text(&db, &old.hash, "# new\nbody").unwrap();

    assert_ne!(new_hash, old.hash);
    assert_eq!(
        fs::read_to_string(library.join("notes.md")).unwrap(),
        "# new\nbody"
    );
    let books = list_library(&db).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].hash, new_hash);
    assert_eq!(books[0].size, 10);
    let store = LibraryStore::open(&db).unwrap();
    assert!(store.get_progress(&old.hash).unwrap().is_none());
    assert_eq!(store.get_progress(&new_hash).unwrap().unwrap().percent, 0.5);
    assert_eq!(
        save_book_text(&db, &new_hash, "# new\nbody").unwrap(),
        new_hash
    );
}

#[test]
fn saving_text_rejects_pdfs_and_content_collisions() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "a.md", b"alpha");
    write(&library, "b.md", b"beta");
    write(&library, "paper.pdf", b"%PDF-1.4");
    let db = dir.path().join("library.db");
    import_directory_at(&db, &library, 1).unwrap();
    let books = list_library(&db).unwrap();
    let a = books.iter().find(|b| b.path.ends_with("a.md")).unwrap();
    let b = books.iter().find(|b| b.path.ends_with("b.md")).unwrap();
    let pdf = books
        .iter()
        .find(|b| b.path.ends_with("paper.pdf"))
        .unwrap();

    assert!(save_book_text(&db, &pdf.hash, "x").is_err());
    assert!(save_book_text(&db, &a.hash, "beta").is_err());
    assert_eq!(fs::read_to_string(library.join("a.md")).unwrap(), "alpha");
    assert!(save_book_text(&db, &b.hash, "gamma").unwrap() != b.hash);
}
