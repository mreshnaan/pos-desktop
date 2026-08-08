#![cfg(test)]

use super::*;
use tempfile::tempdir;

#[test]
fn save_writes_the_file_with_the_given_name() {
    let dir = tempdir().unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"hello", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice.pdf"));
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
}

#[test]
fn save_appends_a_numeric_suffix_when_the_filename_already_exists() {
    let dir = tempdir().unwrap();
    do_save_bytes_to_downloads(dir.path(), b"first", "invoice.pdf").unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"second", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice (1).pdf"));
    assert_eq!(std::fs::read(&path).unwrap(), b"second");
    // The original file must be untouched, not overwritten.
    assert_eq!(std::fs::read(dir.path().join("invoice.pdf")).unwrap(), b"first");
}

#[test]
fn save_appends_the_next_suffix_when_multiple_numbered_files_already_exist() {
    let dir = tempdir().unwrap();
    do_save_bytes_to_downloads(dir.path(), b"a", "invoice.pdf").unwrap();
    do_save_bytes_to_downloads(dir.path(), b"b", "invoice.pdf").unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"c", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice (2).pdf"));
}

#[test]
fn save_creates_the_directory_if_it_doesnt_exist() {
    let parent = tempdir().unwrap();
    let dir = parent.path().join("does-not-exist-yet");

    let path = do_save_bytes_to_downloads(&dir, b"data", "invoice.pdf").unwrap();

    assert!(path.exists());
}

#[test]
fn save_ignores_directory_components_in_the_filename() {
    let dir = tempdir().unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"data", "../../evil.pdf").unwrap();

    assert_eq!(path, dir.path().join("evil.pdf"));
    assert!(path.starts_with(dir.path()));
}
