//! Manifest round-trip, atomic writes, recency and file-name safety.

use std::fs;
use std::path::Path;

use gif_search::library::manifest::{Kind, MANIFEST_NAME, Manifest, Source};
use gif_search::library::{Entry, Library, LibraryError, RenameError, safe_stem, write_atomic};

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
        compression_failed: false,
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
        compression_failed: true,
        ..entry("two", "two.webp", Kind::Webp, 22)
    });

    manifest.save(&manifest_path(dir.path())).unwrap();
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();

    assert_eq!(reloaded, manifest);
}

#[test]
fn a_manifest_without_compression_failed_loads_it_as_false() {
    let dir = tempfile::tempdir().unwrap();
    let path = manifest_path(dir.path());
    let mut manifest = Manifest::new();
    manifest.entries.push(entry("old", "old.gif", Kind::Gif, 1));
    manifest.save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("compression_failed"),
        "an unflagged entry is written without the key, like an older manifest: {text}"
    );

    let reloaded = Manifest::load(&path).unwrap();

    assert!(!reloaded.entries[0].compression_failed);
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
            .add_bytes(
                id,
                "Title",
                kind,
                10,
                20,
                Source::Remote,
                1,
                false,
                b"bytes",
            )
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
        .add_bytes(
            id,
            "My cat",
            Kind::Gif,
            10,
            20,
            Source::Import,
            1,
            false,
            b"bytes",
        )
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
            false,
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
            false,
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
        .add_bytes(
            "cat",
            "Cat",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            false,
            b"new",
        )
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
fn safe_stem_never_makes_a_hidden_file() {
    assert_eq!(safe_stem(".hidden"), "hidden");
    assert_eq!(safe_stem("..."), "media");
    assert_eq!(safe_stem(".a.b"), "a.b");
}

#[test]
fn a_failed_manifest_save_rolls_back_the_media_file_and_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let manifest = manifest_path(dir.path());
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();

    let error = library
        .add_bytes(
            "cat",
            "Cat",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            false,
            b"bytes",
        )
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
            false,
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
            false,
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
        .add_bytes(
            "gone",
            "Gone",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    fs::remove_file(library.path_for(&entry)).unwrap();

    assert!(library.delete("gone", Kind::Gif).unwrap());

    assert!(library.entries().is_empty());
    let reloaded = Manifest::load(&manifest_path(dir.path())).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[cfg(unix)]
#[test]
fn a_failed_delete_leaves_the_library_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes(
            "kept",
            "Kept",
            Kind::Gif,
            10,
            20,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();

    // Replacing the media file with a directory makes `remove_file` fail while the
    // manifest save succeeds, covering the removal-failure rollback.
    let media = dir.path().join("kept.gif");
    fs::remove_file(&media).unwrap();
    fs::create_dir(&media).unwrap();
    let manifest_before = fs::read(manifest_path(dir.path())).unwrap();
    let result = library.delete("kept", Kind::Gif);
    assert!(media.is_dir(), "the directory was not removed");

    assert!(result.is_err(), "the removal failure is reported");
    assert!(
        matches!(result, Err(LibraryError::Io { .. })),
        "the save succeeded so the removal is what failed"
    );
    assert_eq!(library.entries(), [entry], "memory keeps the entry");
    assert!(media.is_dir(), "the blocking directory is still there");
    assert_eq!(
        fs::read(manifest_path(dir.path())).unwrap(),
        manifest_before,
        "the manifest is unchanged"
    );
    assert!(media_files(dir.path()).is_empty(), "no media file remains");
}

#[test]
fn a_delete_whose_manifest_cannot_be_saved_keeps_the_media_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "kept", Kind::Gif, Source::Remote, b"gif");
    let manifest = manifest_path(dir.path());
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();

    let error = library.delete("kept", Kind::Gif).unwrap_err();

    assert!(
        matches!(error, LibraryError::Manifest(_)),
        "the save failure is reported: {error:?}"
    );
    assert_eq!(
        fs::read(dir.path().join(&entry.file)).unwrap(),
        b"gif",
        "the media bytes survive"
    );
    assert!(manifest.is_dir(), "no partial manifest written");
    assert_eq!(library.entries(), [entry], "memory keeps the entry");
}

#[cfg(windows)]
#[test]
fn windows_failed_delete_leaves_the_library_unchanged() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "kept", Kind::Gif, Source::Remote, b"gif");
    let file_path = dir.path().join(&entry.file);

    // An exclusive open without FILE_SHARE_DELETE makes removal fail on Windows.
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file_path)
        .unwrap();
    let manifest_before = fs::read(manifest_path(dir.path())).unwrap();
    let result = library.delete("kept", Kind::Gif);
    drop(_held);

    assert!(result.is_err(), "the removal failure is reported");
    assert_eq!(library.entries(), [entry], "memory keeps the entry");
    assert_eq!(fs::read(&file_path).unwrap(), b"gif");
    assert_eq!(
        fs::read(manifest_path(dir.path())).unwrap(),
        manifest_before,
        "the manifest is unchanged"
    );
    assert_eq!(
        media_files(dir.path()),
        [("kept.gif".to_string(), b"gif".to_vec())],
        "nothing was removed"
    );
}

#[test]
fn bumping_a_variant_is_persisted_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "one",
            "One",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"1",
        )
        .unwrap();
    library
        .add_bytes(
            "two",
            "Two",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            2,
            false,
            b"2",
        )
        .unwrap();
    assert_eq!(library.entries()[0].id, "two");

    assert!(library.bump("one", Kind::Gif).unwrap());
    drop(library);

    let reopened = Library::open(dir.path()).unwrap();
    assert_eq!(reopened.entries()[0].id, "one", "recency is persisted");
}

fn media_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| {
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&path).unwrap(),
            )
        })
        .filter(|(name, _)| name != MANIFEST_NAME)
        .collect();
    files.sort();
    files
}

fn add(library: &mut Library, id: &str, kind: Kind, source: Source, bytes: &[u8]) -> Entry {
    library
        .add_bytes(id, id, kind, 1, 1, source, 1, false, bytes)
        .unwrap()
}

#[test]
fn renaming_an_import_moves_its_file_and_id_and_leaves_the_other_variant() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "old", Kind::Gif, Source::Import, b"old");
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat gif");
    let webp = add(&mut library, "cat", Kind::Webp, Source::Import, b"cat webp");
    add(&mut library, "new", Kind::Gif, Source::Import, b"new");
    let order: Vec<(String, Kind)> = library
        .entries()
        .iter()
        .map(|entry| (entry.id.clone(), entry.kind))
        .collect();

    let renamed = library.rename("cat", Kind::Gif, "Dog").unwrap();
    assert_eq!(
        library.find("Dog", Kind::Gif),
        Some(&renamed),
        "memory follows"
    );
    assert!(library.find("cat", Kind::Gif).is_none());
    drop(library);

    let reopened = Library::open(dir.path()).unwrap();
    let entry = reopened
        .find("Dog", Kind::Gif)
        .expect("the id follows the name");
    assert_eq!(entry, &renamed);
    assert_eq!(
        (entry.title.as_str(), entry.file.as_str()),
        ("Dog", "Dog.gif")
    );
    assert!(
        reopened.find("cat", Kind::Gif).is_none(),
        "the old id is gone"
    );
    assert_eq!(fs::read(dir.path().join("Dog.gif")).unwrap(), b"cat gif");
    assert!(!dir.path().join("cat.gif").exists(), "the old file is gone");
    assert_eq!(
        reopened.find("cat", Kind::Webp),
        Some(&webp),
        "the WebP entry is untouched"
    );
    assert_eq!(fs::read(dir.path().join("cat.webp")).unwrap(), b"cat webp");
    let renamed_order: Vec<(String, Kind)> = reopened
        .entries()
        .iter()
        .map(|entry| (entry.id.clone(), entry.kind))
        .collect();
    let expected: Vec<(String, Kind)> = order
        .into_iter()
        .map(|(id, kind)| {
            if (id.as_str(), kind) == ("cat", Kind::Gif) {
                ("Dog".to_string(), kind)
            } else {
                (id, kind)
            }
        })
        .collect();
    assert_eq!(renamed_order, expected, "recency order is unchanged");
}

#[test]
fn renaming_a_klipy_item_keeps_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "abc123", Kind::Gif, Source::Remote, b"remote");

    let renamed = library.rename("abc123", Kind::Gif, "Funny cat").unwrap();
    assert_eq!(
        library.find("abc123", Kind::Gif),
        Some(&renamed),
        "memory follows"
    );
    assert_eq!(renamed.file, "Funny cat.gif");
    drop(library);

    let reopened = Library::open(dir.path()).unwrap();
    let entry = reopened.find("abc123", Kind::Gif).expect("the id is kept");
    assert_eq!(entry.title, "Funny cat");
    assert_eq!(entry.file, "Funny cat.gif");
    assert_eq!(entry.source, Source::Remote);
    assert_eq!(
        fs::read(dir.path().join("Funny cat.gif")).unwrap(),
        b"remote"
    );
}

#[test]
fn a_renamed_file_name_is_sanitised_inside_the_library() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("library");
    let mut library = Library::open(&dir).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");

    let entry = library.rename("cat", Kind::Gif, "../escape").unwrap();

    let file = format!("{}.gif", safe_stem("../escape"));
    assert_eq!(entry.file, file);
    assert_eq!(fs::read(dir.join(&file)).unwrap(), b"cat");
    let outside: Vec<String> = fs::read_dir(parent.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        outside,
        ["library"],
        "nothing is written outside the library"
    );
}

#[test]
fn a_blank_name_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    let manifest = fs::read(manifest_path(dir.path())).unwrap();
    let files = media_files(dir.path());

    let error = library.rename("cat", Kind::Gif, "  \t ").unwrap_err();

    assert!(matches!(error, RenameError::Blank), "{error}");
    assert_eq!(fs::read(manifest_path(dir.path())).unwrap(), manifest);
    assert_eq!(media_files(dir.path()), files);
}

#[test]
fn a_name_another_file_of_the_same_type_has_is_refused_and_overwrites_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    add(&mut library, "dog", Kind::Gif, Source::Remote, b"dog");
    fs::write(dir.path().join("fox.gif"), b"untracked").unwrap();
    let manifest = fs::read(manifest_path(dir.path())).unwrap();
    let files = media_files(dir.path());

    for taken in ["dog", "fox"] {
        let error = library.rename("cat", Kind::Gif, taken).unwrap_err();
        let file = format!("{taken}.gif");
        assert!(
            matches!(&error, RenameError::Taken(name) if name == &file),
            "{error}"
        );
        assert_eq!(error.to_string(), RenameError::Taken(file).to_string());
    }

    assert_eq!(fs::read(manifest_path(dir.path())).unwrap(), manifest);
    assert_eq!(media_files(dir.path()), files, "every file keeps its bytes");
}

#[test]
fn a_name_only_a_file_of_the_other_type_has_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    add(&mut library, "dog", Kind::Webp, Source::Import, b"dog");

    library.rename("cat", Kind::Gif, "dog").unwrap();

    assert_eq!(fs::read(dir.path().join("dog.gif")).unwrap(), b"cat");
    assert_eq!(fs::read(dir.path().join("dog.webp")).unwrap(), b"dog");
}

#[test]
fn an_unchanged_name_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    // A Klipy item's title differs from its file stem, so an unchanged title must not move it.
    let entry = library
        .add_bytes(
            "abc123",
            "Funny",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"remote",
        )
        .unwrap();
    let manifest = fs::read(manifest_path(dir.path())).unwrap();

    assert_eq!(
        library.rename("abc123", Kind::Gif, " Funny ").unwrap(),
        entry
    );

    assert_eq!(fs::read(manifest_path(dir.path())).unwrap(), manifest);
    assert!(
        dir.path().join("abc123.gif").exists(),
        "the file is not moved"
    );
    assert_eq!(library.entries(), [entry]);
}

#[test]
fn a_failed_manifest_save_rolls_back_the_file_rename() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    let manifest = manifest_path(dir.path());
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();

    let error = library.rename("cat", Kind::Gif, "Dog").unwrap_err();

    assert!(error.to_string().contains(MANIFEST_NAME), "{error}");
    assert_eq!(fs::read(dir.path().join("cat.gif")).unwrap(), b"cat");
    assert!(
        !dir.path().join("Dog.gif").exists(),
        "the file rename is rolled back"
    );
    assert_eq!(library.entries(), [entry], "memory is unchanged");
}

#[test]
fn an_import_cannot_take_the_id_of_another_variant_of_its_type() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    add(&mut library, "dog", Kind::Gif, Source::Remote, b"dog");
    library.rename("dog", Kind::Gif, "Funny").unwrap();
    assert!(
        !dir.path().join("dog.gif").exists(),
        "the file name itself is free"
    );
    let manifest = fs::read(manifest_path(dir.path())).unwrap();

    let error = library.rename("cat", Kind::Gif, "dog").unwrap_err();

    assert!(matches!(error, RenameError::Taken(_)), "{error}");
    assert_eq!(fs::read(manifest_path(dir.path())).unwrap(), manifest);
    assert_eq!(fs::read(dir.path().join("cat.gif")).unwrap(), b"cat");
}

#[cfg(unix)]
#[test]
fn a_rename_never_replaces_a_target_that_appeared_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    // A dangling symlink is on disk although `exists()` says it is not, like a file that
    // appears between the check and the move.
    let target = dir.path().join("new.gif");
    std::os::unix::fs::symlink("nowhere", &target).unwrap();
    let manifest = fs::read(manifest_path(dir.path())).unwrap();

    let error = library.rename("cat", Kind::Gif, "new").unwrap_err();

    assert_eq!(
        error.to_string(),
        RenameError::Taken("new.gif".to_string()).to_string()
    );
    assert_eq!(
        fs::read_link(&target).unwrap(),
        Path::new("nowhere"),
        "the target is untouched"
    );
    assert_eq!(fs::read(dir.path().join("cat.gif")).unwrap(), b"cat");
    assert_eq!(fs::read(manifest_path(dir.path())).unwrap(), manifest);
    assert_eq!(library.entries(), [entry]);
}

#[cfg(windows)]
#[test]
fn windows_failed_rename_rolls_back_and_leaves_both_files() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "cat", Kind::Gif, Source::Import, b"cat");
    let from = dir.path().join(&entry.file);
    let manifest_before = fs::read(manifest_path(dir.path())).unwrap();

    // An exclusive open lets the hard link land but makes removing the source fail.
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&from)
        .unwrap();
    let error = library.rename("cat", Kind::Gif, "new").unwrap_err();
    drop(_held);

    assert!(
        matches!(error, RenameError::Library(_)),
        "the move failure is reported, not Taken: {error}"
    );
    assert_eq!(fs::read(&from).unwrap(), b"cat", "the source survives");
    assert!(
        !dir.path().join("new.gif").exists(),
        "the half-moved target is cleaned up"
    );
    assert_eq!(
        fs::read(manifest_path(dir.path())).unwrap(),
        manifest_before
    );
    assert_eq!(library.entries(), [entry]);
}

#[test]
fn two_library_directories_opened_in_turn_stay_separate() {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let mut first = Library::open(first_dir.path()).unwrap();
    add(&mut first, "cat", Kind::Gif, Source::Remote, b"cat");
    drop(first);
    let first_files = media_files(first_dir.path());
    let first_manifest = fs::read(manifest_path(first_dir.path())).unwrap();

    let mut second = Library::open(second_dir.path()).unwrap();
    add(&mut second, "dog", Kind::Gif, Source::Remote, b"dog");

    let ids = |library: &Library| -> Vec<String> {
        library
            .entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect()
    };
    assert_eq!(ids(&Library::open(second_dir.path()).unwrap()), ["dog"]);
    assert_eq!(ids(&Library::open(first_dir.path()).unwrap()), ["cat"]);
    assert_eq!(media_files(first_dir.path()), first_files);
    assert_eq!(
        fs::read(manifest_path(first_dir.path())).unwrap(),
        first_manifest
    );
}

#[cfg(windows)]
#[test]
fn windows_saves_media_whose_id_is_a_reserved_device_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(&mut library, "NUL.photo", Kind::Gif, Source::Remote, b"cat");
    assert_eq!(entry.file, "_NUL.photo.gif");
    assert_eq!(fs::read(dir.path().join(&entry.file)).unwrap(), b"cat");
}

#[cfg(windows)]
#[test]
fn windows_safe_stem_rejects_reserved_characters() {
    assert_eq!(safe_stem("a:b"), "a_b");
    assert_eq!(safe_stem("a?b"), "a_b");
    assert_eq!(safe_stem("a*b"), "a_b");
    assert_eq!(safe_stem("a\"b"), "a_b");
    assert_eq!(safe_stem("a<b>c"), "a_b_c");
    assert_eq!(safe_stem("a/b\\c:d"), "a_b_c_d");
    assert_eq!(safe_stem("con"), "_con");
    assert_eq!(safe_stem("COM1.gif"), "_COM1.gif");
}

#[cfg(windows)]
#[test]
fn windows_safe_stem_trims_trailing_spaces_and_dots() {
    assert_eq!(safe_stem("photo..."), "photo");
    assert_eq!(safe_stem("trailing "), "trailing");
    assert_eq!(safe_stem("name. "), "name");
}

#[cfg(windows)]
#[test]
fn windows_hostile_ids_stay_inside_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = add(
        &mut library,
        "a:b/c?d",
        Kind::Gif,
        Source::Remote,
        b"hostile",
    );
    assert_eq!(entry.file, "a_b_c_d.gif");
    let path = dir.path().join(&entry.file);
    assert_eq!(path.parent(), Some(dir.path()));
    assert_eq!(fs::read(&path).unwrap(), b"hostile");
}

#[cfg(windows)]
#[test]
fn windows_case_only_rename_keeps_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    add(&mut library, "cat", Kind::Gif, Source::Remote, b"cat");

    let renamed = library.rename("cat", Kind::Gif, "Cat").unwrap();

    assert_eq!(renamed.title, "Cat");
    assert_eq!(renamed.file, "Cat.gif");
    assert_eq!(fs::read(dir.path().join("Cat.gif")).unwrap(), b"cat");
    let gifs: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_lowercase().ends_with(".gif"))
        .collect();
    assert_eq!(gifs, ["Cat.gif"], "the old casing is gone: {gifs:?}");
    let reloaded = Library::open(dir.path()).unwrap();
    assert_eq!(reloaded.entries()[0].file, "Cat.gif");
}
