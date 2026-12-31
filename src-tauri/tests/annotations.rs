use std::fs;
use std::path::Path;

use spectacles_lib::import::{
    add_annotation, delete_annotation, import_files, list_annotations, update_annotation,
};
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
fn annotations_roundtrip_and_persist() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "notes.md", b"# notes\n");
    let db = dir.path().join("library.db");
    import_files(&db, &[library.join("notes.md")]).unwrap();
    let hash = spectacles_lib::import::list_library(&db).unwrap()[0]
        .hash
        .clone();

    let first = add_annotation(
        &db,
        &hash,
        r#"{"kind":"text","start":2,"end":7,"percent":0.1}"#,
        "notes",
        "",
    )
    .unwrap();
    let second =
        add_annotation(&db, &hash, r#"{"kind":"pdf","page":2}"#, "quote", "initial").unwrap();
    assert_eq!(first.id.len(), 36, "annotation ids are UUIDs");
    assert_ne!(first.id, second.id);
    assert_eq!(first.quote, "notes");
    assert_eq!(second.note, "initial");

    let updated = update_annotation(&db, &first.id, "edited note")
        .unwrap()
        .expect("updated");
    assert_eq!(updated.note, "edited note");
    assert!(updated.updated_at >= updated.created_at);
    assert!(update_annotation(&db, "missing-id", "x").unwrap().is_none());

    let listed = list_annotations(&db, &hash).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].note, "edited note");
    assert_eq!(listed[1].note, "initial");

    assert!(delete_annotation(&db, &second.id).unwrap());
    assert!(!delete_annotation(&db, &second.id).unwrap());
    assert_eq!(list_annotations(&db, &hash).unwrap().len(), 1);
}

#[test]
fn annotation_inputs_are_validated() {
    let dir = temp();
    let library = dir.path().join("books");
    write(&library, "notes.md", b"# notes\n");
    let db = dir.path().join("library.db");
    import_files(&db, &[library.join("notes.md")]).unwrap();
    let hash = spectacles_lib::import::list_library(&db).unwrap()[0]
        .hash
        .clone();

    assert!(
        add_annotation(&db, "not-a-hash", "{}", "q", "")
            .unwrap_err()
            .contains("invalid book hash")
    );
    assert!(
        add_annotation(&db, &hash, "{}", "   ", "")
            .unwrap_err()
            .contains("quote")
    );
    assert!(
        add_annotation(&db, &hash, "", "q", "")
            .unwrap_err()
            .contains("locator")
    );
    assert!(
        add_annotation(&db, &hash, "{}", &"x".repeat(4_001), "")
            .unwrap_err()
            .contains("quote is too long")
    );
    assert!(
        add_annotation(&db, &hash, "{}", "q", &"x".repeat(20_001))
            .unwrap_err()
            .contains("note is too long")
    );
    assert!(
        update_annotation(&db, "some-id", &"x".repeat(20_001))
            .unwrap_err()
            .contains("note is too long")
    );
    let missing = "f".repeat(64);
    assert!(list_annotations(&db, &missing).unwrap().is_empty());
}
