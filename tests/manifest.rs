//! Manifest round-trip, atomic writes, recency and file-name safety.

use std::fs;
use std::path::Path;

use gif_search::library::manifest::{Kind, MANIFEST_NAME, Manifest, Source};
use gif_search::library::{Entry, Library, safe_stem, write_atomic};

fn manifest_path(dir: &Path) -> std::path::PathBuf {
    dir.join(MANIFEST_NAME)
}

fn entry(id: &str, file: &str, kind: Kind, added_at: u64) -> Entry {
    Entry {
        id: id.to_string(),
        title: format!("Title {id}"),
        file: file.to_string(),
        kind,
        width: 120,
        height: 90,
        source: Source::Remote,
        added_at,
    }
}

#[test]
fn a_directory_without_a_manifest_loads_empty_and_saves_a_valid_one() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert!(manifest.entries.is_empty());

    manifest.save(&manifest_path(dir.path())).unwrap();

    let text = fs::read_to_string(manifest_path(dir.path())).unwrap();
    assert!(text.contains("version"), "{text}");
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[test]
fn opening_a_new_library_creates_the_manifest() {
    let dir = tempfile::tempdir().unwrap();

    let library = Library::open(dir.path()).unwrap();

    assert!(library.entries().is_empty());
    assert!(
        dir.path().join(MANIFEST_NAME).is_file(),
        "the directory is created along with manifest.json"
    );
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[test]
fn save_and_load_preserve_every_field_of_every_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = Manifest::new();
    manifest
        .entries
        .push(entry("one", "one.gif", Kind::Gif, 11));
    manifest.entries.push(Entry {
        title: "Imported picture".to_string(),
        source: Source::Import,
        ..entry("two", "two.webp", Kind::Webp, 22)
    });

    manifest.save(&manifest_path(dir.path())).unwrap();
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();

    assert_eq!(reloaded, manifest);
}

#[test]
fn a_failed_atomic_write_keeps_the_previous_manifest_and_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = manifest_path(dir.path());
    let original = Manifest::new();
    original.save(&path).unwrap();
    let before = fs::read(&path).unwrap();

    let mut newer = Manifest::new();
    newer.entries.push(entry("new", "new.gif", Kind::Gif, 1));
    let error = newer
        .save_with(&path, |temp, bytes| {
            // Write the temp file first, then fail: a failure before anything exists would
            // make "no temp file left" pass without exercising the cleanup.
            fs::write(temp, bytes).unwrap();
            Err(std::io::Error::other("disk full"))
        })
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains(&path.to_string_lossy().to_string())
    );

    assert_eq!(fs::read(&path).unwrap(), before, "manifest untouched");
    assert_eq!(Manifest::load(&path).unwrap().entries, original.entries);
    let leftovers: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != MANIFEST_NAME)
        .collect();
    assert!(leftovers.is_empty(), "no temp file left: {leftovers:?}");
}

#[test]
fn corrupt_json_is_an_error_that_names_the_manifest_and_is_not_reset() {
    let dir = tempfile::tempdir().unwrap();
    let path = manifest_path(dir.path());
    fs::write(&path, b"{ this is not json").unwrap();

    let error = Manifest::load(&path).unwrap_err();

    assert!(
        error
            .to_string()
            .contains(&path.to_string_lossy().to_string())
    );
    assert_eq!(fs::read(&path).unwrap(), b"{ this is not json");
}

#[test]
fn bump_brings_exactly_that_variant_to_the_front() {
    let mut manifest = Manifest::new();
    manifest.entries.push(entry("a", "a.gif", Kind::Gif, 3));
    manifest.entries.push(entry("b", "b.gif", Kind::Gif, 2));
    manifest.entries.push(entry("a", "a.webp", Kind::Webp, 1));

    assert!(manifest.bump("b", Kind::Gif));

    let order: Vec<(&str, Kind)> = manifest
        .entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry.kind))
        .collect();
    assert_eq!(
        order,
        [("b", Kind::Gif), ("a", Kind::Gif), ("a", Kind::Webp)]
    );
    assert!(!manifest.bump("missing", Kind::Gif));
}

#[test]
fn ids_that_would_escape_the_directory_are_flattened_inside_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();

    for (id, kind) in [("../x", Kind::Gif), ("a/b", Kind::Webp), ("..", Kind::Gif)] {
        let entry = library
            .add_bytes(id, "Title", kind, 10, 20, Source::Remote, 1, b"bytes")
            .unwrap();
        let path = library.path_for(&entry);
        assert_eq!(path.parent(), Some(dir.path()), "{id} escaped: {path:?}");
        assert!(path.is_file(), "{id} was written");
    }
}

#[test]
fn imported_basenames_keep_spaces_and_punctuation() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let id = "My cat (best!)";

    let entry = library
        .add_bytes(id, "My cat", Kind::Gif, 10, 20, Source::Import, 1, b"bytes")
        .unwrap();

    let file = library.path_for(&entry);
    let name = file.file_name().unwrap().to_string_lossy();
    assert!(name.contains("My cat (best!)"), "{name}");
    assert_eq!(file.parent(), Some(dir.path()));
}

#[test]
fn a_filename_collision_gets_a_numeric_suffix_and_overwrites_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    assert_eq!(safe_stem("a/b"), safe_stem("a_b"), "the two ids collide");

    let first = library
        .add_bytes(
            "a/b",
            "First",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            b"first",
        )
        .unwrap();
    let second = library
        .add_bytes(
            "a_b",
            "Second",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            2,
            b"second",
        )
        .unwrap();

    assert_eq!(first.file, "a_b.gif");
    assert_eq!(second.file, "a_b-1.gif");
    assert_eq!(fs::read(library.path_for(&first)).unwrap(), b"first");
    assert_eq!(fs::read(library.path_for(&second)).unwrap(), b"second");
    assert_eq!(library.entries().len(), 2);
}

#[test]
fn a_file_copied_in_by_hand_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("cat.gif"), b"hand copied").unwrap();
    let mut library = Library::open(dir.path()).unwrap();

    let entry = library
        .add_bytes("cat", "Cat", Kind::Gif, 10, 20, Source::Remote, 1, b"new")
        .unwrap();

    assert_eq!(entry.file, "cat-1.gif");
    assert_eq!(
        fs::read(dir.path().join("cat.gif")).unwrap(),
        b"hand copied",
        "the untracked file keeps its bytes"
    );
    assert_eq!(fs::read(library.path_for(&entry)).unwrap(), b"new");
}

#[test]
fn safe_stem_flattens_paths_and_rejects_empty_names() {
    assert_eq!(safe_stem("a/b"), "a_b");
    assert_eq!(safe_stem("a//b"), "a__b");
    assert_eq!(safe_stem("a_b"), "a_b");
    assert_eq!(safe_stem("/etc/passwd"), "_etc_passwd");
    assert_eq!(safe_stem(".."), "media");
    assert_eq!(safe_stem("."), "media");
}

#[test]
fn a_failed_manifest_save_rolls_back_the_media_file_and_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let manifest = manifest_path(dir.path());
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();

    let error = library
        .add_bytes("cat", "Cat", Kind::Gif, 10, 20, Source::Remote, 1, b"bytes")
        .unwrap_err();

    assert!(error.to_string().contains(MANIFEST_NAME));
    assert!(library.entries().is_empty(), "no in-memory entry");
    assert!(
        !dir.path().join("cat.gif").exists(),
        "the media file is rolled back"
    );
    let leftovers: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "no temp file left: {leftovers:?}");
}

#[test]
fn a_failed_atomic_write_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("taken");
    fs::create_dir(&target).unwrap();

    let error = write_atomic(&target, b"bytes").unwrap_err();
    assert!(error.to_string().contains("taken"));

    let leftovers: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "no temp file left: {leftovers:?}");
}

#[test]
fn deleting_one_variant_leaves_the_other_variant_and_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let gif = library
        .add_bytes(
            "shared",
            "Shared",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            b"gif",
        )
        .unwrap();
    let webp = library
        .add_bytes(
            "shared",
            "Shared",
            Kind::Webp,
            10,
            20,
            Source::Remote,
            2,
            b"webp",
        )
        .unwrap();
    let gif_path = library.path_for(&gif);
    let webp_path = library.path_for(&webp);

    assert!(library.delete("shared", Kind::Gif).unwrap());

    assert!(!gif_path.exists(), "deleted variant file is gone");
    assert!(webp_path.exists(), "the other variant survives");
    assert_eq!(library.entries(), [webp.clone()]);

    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert_eq!(reloaded.entries, [webp], "removal is persisted");
}

#[test]
fn deleting_an_entry_whose_file_vanished_still_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes("gone", "Gone", Kind::Gif, 10, 20, Source::Remote, 1, b"gif")
        .unwrap();
    fs::remove_file(library.path_for(&entry)).unwrap();

    assert!(library.delete("gone", Kind::Gif).unwrap());

    assert!(library.entries().is_empty());
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[test]
fn a_failed_delete_leaves_the_library_unchanged() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes("kept", "Kept", Kind::Gif, 10, 20, Source::Remote, 1, b"gif")
        .unwrap();

    // A write-protected library directory makes removing the media file fail.
    let mut perms = fs::metadata(dir.path()).unwrap().permissions();
    perms.set_mode(0o555);
    fs::set_permissions(dir.path(), perms.clone()).unwrap();
    let result = library.delete("kept", Kind::Gif);
    perms.set_mode(0o755);
    fs::set_permissions(dir.path(), perms).unwrap();

    assert!(result.is_err(), "the removal failure is reported");
    assert_eq!(library.entries(), [entry], "memory keeps the entry");
}

#[test]
fn bumping_a_variant_is_persisted_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes("one", "One", Kind::Gif, 1, 1, Source::Remote, 1, b"1")
        .unwrap();
    library
        .add_bytes("two", "Two", Kind::Gif, 1, 1, Source::Remote, 2, b"2")
        .unwrap();
    assert_eq!(library.entries()[0].id, "two");

    assert!(library.bump("one", Kind::Gif).unwrap());
    drop(library);

    let reopened = Library::open(dir.path()).unwrap();
    assert_eq!(reopened.entries()[0].id, "one", "recency is persisted");
}
