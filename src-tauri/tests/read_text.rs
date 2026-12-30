use std::fs;
use std::path::Path;

use spectacles_lib::import::{import_directory_at, list_library, read_book_bytes, read_book_text};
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
