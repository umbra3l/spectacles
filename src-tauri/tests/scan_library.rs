use std::fs;
use std::path::Path;

use spectacles_lib::library::{BookFormat, scan_files, scan_library};
use tempfile::TempDir;

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn temp() -> TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn finds_supported_files_recursively() {
    let dir = temp();
    let root = dir.path();
    write(root, "a.epub", b"epub-a");
    write(root, "sub/b.PDF", b"pdf-b");
    write(root, "sub/c.md", b"# md");
    write(root, "sub/deeper/d.txt", b"text");

    let books = scan_library(root).unwrap();

    assert_eq!(books.len(), 4);
    assert!(books.iter().any(|b| b.format == BookFormat::Epub));
    assert!(books.iter().any(|b| b.format == BookFormat::Pdf));
    assert!(books.iter().any(|b| b.format == BookFormat::Markdown));
    assert!(books.iter().any(|b| b.format == BookFormat::Txt));
}

#[test]
fn ignores_hidden_and_unsupported_entries() {
    let dir = temp();
    let root = dir.path();
    write(root, "a.epub", b"a");
    write(root, ".hidden/b.epub", b"b");
    write(root, "notes.rst", b"nope");
    write(root, "cover.jpg", b"img");

    let books = scan_library(root).unwrap();

    assert_eq!(books.len(), 1);
    assert_eq!(books[0].path, root.join("a.epub"));
}

#[test]
fn recognizes_extensions_case_insensitively() {
    let dir = temp();
    let root = dir.path();
    write(root, "BOOK.EPUB", b"1");
    write(root, "Paper.PdF", b"2");
    write(root, "NOTES.Markdown", b"3");
    write(root, "readme.TXT", b"4");

    let books = scan_library(root).unwrap();

    assert_eq!(books.len(), 4);
    assert!(books.iter().any(|b| b.format == BookFormat::Epub));
    assert!(books.iter().any(|b| b.format == BookFormat::Pdf));
    assert!(books.iter().any(|b| b.format == BookFormat::Markdown));
    assert!(books.iter().any(|b| b.format == BookFormat::Txt));
}

#[test]
fn deduplicates_identical_content() {
    let dir = temp();
    let root = dir.path();
    write(root, "a.epub", b"same bytes");
    write(root, "copy.epub", b"same bytes");
    write(root, "other.epub", b"different");

    let books = scan_library(root).unwrap();

    assert_eq!(books.len(), 2);
    assert!(books.iter().any(|b| b.path == root.join("a.epub")));
    assert!(!books.iter().any(|b| b.path == root.join("copy.epub")));
    assert!(books.iter().all(|b| b.hash.len() == 64));
}

#[test]
fn sorts_results_by_path() {
    let dir = temp();
    let root = dir.path();
    write(root, "z.epub", b"z");
    write(root, "a.epub", b"a");
    write(root, "m.pdf", b"m");

    let books = scan_library(root).unwrap();
    let paths: Vec<_> = books.iter().map(|b| b.path.clone()).collect();
    let mut sorted = paths.clone();
    sorted.sort();
    assert_eq!(paths, sorted);
}

#[test]
fn empty_directory_yields_no_books() {
    let dir = temp();

    let books = scan_library(dir.path()).unwrap();

    assert!(books.is_empty());
}

#[test]
fn missing_root_is_an_error() {
    let dir = temp();
    let missing = dir.path().join("does-not-exist");

    assert!(scan_library(&missing).is_err());
}

#[test]
fn scan_files_picks_only_selected_supported_files() {
    let dir = temp();
    let root = dir.path();
    write(root, "a.epub", b"a");
    write(root, "copy.epub", b"a");
    write(root, "d.txt", b"d");
    write(root, "skip.pdf", b"skip");
    write(root, "skip.jpg", b"img");
    write(root, "unpicked.pdf", b"unpicked");

    let picks = vec![
        root.join("d.txt"),
        root.join("copy.epub"),
        root.join("a.epub"),
        root.join("skip.jpg"),
        root.join("skip.pdf"),
        root.join("missing.txt"),
        root.to_path_buf(),
    ];
    let books = scan_files(&picks).unwrap();

    let names: Vec<_> = books
        .iter()
        .map(|b| b.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["a.epub", "d.txt", "skip.pdf"]);
    assert_eq!(books[0].format, BookFormat::Epub);
    assert_eq!(books[1].format, BookFormat::Txt);
    assert_eq!(books[2].format, BookFormat::Pdf);
    assert!(scan_files(&[]).unwrap().is_empty());
}
