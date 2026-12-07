//! Startup scan: self-healing the manifest and feeding the home grid from the library.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use common::{cell_keys, fixture, footer_text, press, render};
use gif_search::app::{self, AppState, view};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::keybinds::Action;
use gif_search::klipy::EmptySource;
use gif_search::library::manifest::{Kind, MANIFEST_NAME, Manifest};
use gif_search::library::{self, Library, MAX_GIF_BYTES};
use gif_search::ui::footer;
use rune::{Env, Runtime};

/// What the fake `magick` writes for a first-frame WebP: WebP magic, distinct from every fixture.
const CONVERTED: &[u8] = b"RIFF\x10\0\0\0WEBPVP8 converted";

/// A fake ImageMagick that is `Send + Sync`, because the startup pipeline runs it off the UI
/// thread. A `.webp` output gets [`CONVERTED`], a `.gif` output the small `square.gif` fixture.
/// With a gate it blocks until the test releases it (or five seconds pass).
#[derive(Default)]
struct FakeRunner {
    calls: AtomicUsize,
    fail: bool,
    started: AtomicBool,
    gate: Mutex<Option<mpsc::Receiver<()>>>,
}

impl FakeRunner {
    fn failing() -> Self {
        Self {
            fail: true,
            ..Self::default()
        }
    }

    /// A runner that blocks inside `magick` until the returned sender sends or drops.
    fn gated() -> (Self, mpsc::Sender<()>) {
        let (sender, receiver) = mpsc::channel();
        let runner = Self {
            gate: Mutex::new(Some(receiver)),
            ..Self::default()
        };
        (runner, sender)
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        _stdin: &[u8],
        _timeout: Duration,
    ) -> Result<(), CommandError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.started.store(true, Ordering::SeqCst);
        if let Some(gate) = self.gate.lock().unwrap().as_ref() {
            let _ = gate.recv_timeout(Duration::from_secs(5));
        }
        if self.fail {
            return Err(CommandError::Failed {
                program: program.to_string(),
                status: 1,
                stderr: "boom".to_string(),
            });
        }
        let output = PathBuf::from(args.last().expect("output argument"));
        let bytes = if output.extension().is_some_and(|ext| ext == "webp") {
            CONVERTED.to_vec()
        } else {
            fs::read(fixture("square.gif")).unwrap()
        };
        fs::write(output, bytes).unwrap();
        Ok(())
    }
}

fn library_in(dir: &Path) -> Library {
    Library::open(dir).unwrap()
}

fn start(config_dir: &Path, library: Library) -> AppState {
    start_with(config_dir, library, Arc::new(FakeRunner::default()))
}

fn start_with(config_dir: &Path, library: Library, runner: Arc<FakeRunner>) -> AppState {
    common::start(config_dir, library, Rc::new(EmptySource), Some(runner))
}

fn write_gif(path: &Path) {
    fs::write(path, fs::read(fixture("square.gif")).unwrap()).unwrap();
}

fn set_mtime(path: &Path, seconds: u64) {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(time))
        .unwrap();
}

#[test]
fn an_empty_library_shows_the_focused_grid_and_hints() {
    let config = tempfile::tempdir().unwrap();
    let library_dir = tempfile::tempdir().unwrap();
    let library = library_in(library_dir.path());

    let runtime = render(start(config.path(), library));

    assert!(runtime.state.items.is_empty());
    assert_eq!(runtime.presented_focus_key().as_deref(), Some("grid"));
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.key.as_deref() == Some("footer-hints"))
    );
}

#[test]
fn dot_and_temp_files_are_ignored_by_the_scan() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("visible.gif"));
    write_gif(&dir.path().join(".hidden.gif"));
    write_gif(&dir.path().join(".gif-search-1.0.compressed.gif"));
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    let ids: Vec<&str> = state.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["visible"]);
}

#[test]
fn a_gif_copied_in_outside_the_app_appears_at_the_front() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("later.gif"));
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    assert_eq!(state.items[0].id, "later");
    assert_eq!(
        state.items[0].file.as_deref(),
        Some(dir.path().join("later.gif").as_path())
    );
}

#[test]
fn gif_and_webp_of_one_id_are_two_independent_cells() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("square.gif"), dir.path().join("pair.gif")).unwrap();
    fs::copy(fixture("still.webp"), dir.path().join("pair.webp")).unwrap();
    let library = library_in(dir.path());

    let runtime = render(start(config.path(), library));

    assert_eq!(runtime.state.items.len(), 2);
    let keys = cell_keys(&runtime);
    assert!(keys.contains(&"cell-pair-gif".to_string()), "{keys:?}");
    assert!(keys.contains(&"cell-pair-webp".to_string()), "{keys:?}");
}

#[test]
fn zero_byte_and_unknown_files_are_ignored() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("empty.gif"), b"").unwrap();
    fs::write(dir.path().join("random.bin"), b"not media").unwrap();
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    assert!(state.items.is_empty(), "{:?}", state.items.len());
}

#[test]
fn a_manifest_entry_whose_file_vanished_is_dropped() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes(
            "gone",
            "Gone",
            Kind::Gif,
            10,
            10,
            library::Source::Import,
            1,
            false,
            b"bytes",
        )
        .unwrap();
    fs::remove_file(library.path_for(&entry)).unwrap();

    let library = library_in(dir.path());
    let state = start(config.path(), library);

    assert!(state.items.is_empty());
    let reloaded = Manifest::load(&dir.path().join(MANIFEST_NAME)).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[test]
fn recency_orders_by_mtime_and_equal_timestamps_by_filename() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("old.gif"));
    set_mtime(&dir.path().join("old.gif"), 100);
    // Ten ties created out of order, so neither creation nor directory order can pass as the
    // file-name tie-break.
    for name in ["d", "a", "f", "c", "j", "b", "h", "e", "i", "g"] {
        let path = dir.path().join(format!("{name}.gif"));
        write_gif(&path);
        set_mtime(&path, 200);
    }
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    let ids: Vec<&str> = state.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "old"]
    );
}

#[test]
fn home_urls_are_percent_encoded_file_urls() {
    let config = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("Seafile").join("My Gifs");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a cat.gif");
    write_gif(&path);
    let library = library_in(&dir);

    let state = start(config.path(), library);

    let url = state.items[0].thumb.url.clone();
    assert_eq!(url, library::file_url(&path));
    assert!(url.starts_with("file://"));
    assert!(url.contains("%20"), "{url}");
    assert!(!url.contains(' '), "{url}");
}

#[test]
fn the_grid_grows_by_one_cell_for_each_library_entry() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("one.gif"));
    let first = render(start(config.path(), library_in(dir.path())));
    assert_eq!(cell_keys(&first).len(), 1);

    write_gif(&dir.path().join("two.gif"));
    let second = render(start(config.path(), library_in(dir.path())));

    assert_eq!(cell_keys(&second).len(), 2);
}

#[test]
fn selection_clamps_when_the_list_shrinks() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.gif", "b.gif", "c.gif"] {
        write_gif(&dir.path().join(name));
    }
    let mut runtime = render(start(config.path(), library_in(dir.path())));
    assert_eq!(runtime.state.items.len(), 3);

    runtime.update(|state, _| state.selected = 10);
    runtime.frame(1.0 / 60.0);

    assert_eq!(runtime.state.selected, 2);
}

/// A real GIF padded past [`MAX_GIF_BYTES`], so the pipeline compresses it.
fn big_gif_bytes() -> Vec<u8> {
    let mut bytes = fs::read(fixture("square.gif")).unwrap();
    bytes.resize(MAX_GIF_BYTES as usize + 1, 0xff);
    bytes
}

fn home_hints(runtime: &Runtime<AppState>) -> String {
    footer::hints(&runtime.state.config.keybinds, footer::Screen::Home)
}

/// Advances frames until the startup optimisation is done, sleeping so its thread can run.
fn settle(runtime: &mut Runtime<AppState>) {
    for _ in 0..2000 {
        if runtime.state.optimise_queue.is_empty() {
            runtime.frame(1.0 / 60.0);
            return;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the startup optimisation never finished");
}

/// Waits (bounded) until the gated fake runner is inside `magick`.
fn wait_started(runner: &FakeRunner) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !runner.started.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the pipeline never ran");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The non-manifest file names in the library directory, sorted (dot temps included).
fn dir_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != MANIFEST_NAME)
        .collect();
    names.sort();
    names
}

/// `(id, file, kind)` of every manifest entry on disk, in recency order.
fn manifest_rows(dir: &Path) -> Vec<(String, String, Kind)> {
    Library::open(dir)
        .unwrap()
        .entries()
        .iter()
        .map(|entry| (entry.id.clone(), entry.file.clone(), entry.kind))
        .collect()
}

fn row(id: &str, file: &str, kind: Kind) -> (String, String, Kind) {
    (id.to_string(), file.to_string(), kind)
}

fn add_entry(dir: &Path, id: &str) {
    let mut library = Library::open(dir).unwrap();
    library
        .add_bytes(
            id,
            id,
            Kind::Gif,
            0,
            0,
            library::Source::Import,
            1,
            false,
            &fs::read(fixture("square.gif")).unwrap(),
        )
        .unwrap();
}

#[test]
fn a_large_gif_copied_in_is_compressed_in_place_under_the_same_name() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let runner = Arc::new(FakeRunner::default());

    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        runner.clone(),
    ));
    settle(&mut runtime);

    assert_eq!(runner.calls(), 1, "one compression call");
    assert_eq!(
        fs::read(dir.path().join("big.gif")).unwrap(),
        fs::read(fixture("square.gif")).unwrap(),
        "the compressed bytes replaced the file"
    );
    assert_eq!(
        dir_files(dir.path()),
        ["big.gif"],
        "nothing duplicated or left over"
    );
    assert_eq!(
        manifest_rows(dir.path()),
        [row("big", "big.gif", Kind::Gif)]
    );
    assert!(!library_in(dir.path()).entries()[0].compression_failed);
    assert_eq!(runtime.state.items[0].id, "big");
}

#[test]
fn a_png_copied_in_becomes_a_webp_and_the_original_is_removed() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("pixel.png"), dir.path().join("pic.png")).unwrap();
    fs::copy(fixture("pixel.jpg"), dir.path().join("photo.jpg")).unwrap();
    set_mtime(&dir.path().join("pic.png"), 100);
    set_mtime(&dir.path().join("photo.jpg"), 200);

    let mut runtime = render(start(config.path(), library_in(dir.path())));
    settle(&mut runtime);

    assert_eq!(dir_files(dir.path()), ["photo.webp", "pic.webp"]);
    assert_eq!(fs::read(dir.path().join("pic.webp")).unwrap(), CONVERTED);
    assert_eq!(fs::read(dir.path().join("photo.webp")).unwrap(), CONVERTED);
    assert_eq!(
        manifest_rows(dir.path()),
        [
            row("photo", "photo.webp", Kind::Webp),
            row("pic", "pic.webp", Kind::Webp)
        ]
    );
}

#[test]
fn a_png_whose_webp_name_is_taken_gets_a_numeric_suffix_and_overwrites_nothing() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("still.webp"), dir.path().join("pic.webp")).unwrap();
    fs::copy(fixture("pixel.png"), dir.path().join("pic.png")).unwrap();
    set_mtime(&dir.path().join("pic.webp"), 100);
    set_mtime(&dir.path().join("pic.png"), 200);

    let mut runtime = render(start(config.path(), library_in(dir.path())));
    settle(&mut runtime);

    assert_eq!(dir_files(dir.path()), ["pic-1.webp", "pic.webp"]);
    assert_eq!(
        fs::read(dir.path().join("pic.webp")).unwrap(),
        fs::read(fixture("still.webp")).unwrap(),
        "the existing WebP keeps its bytes"
    );
    assert_eq!(fs::read(dir.path().join("pic-1.webp")).unwrap(), CONVERTED);
    assert_eq!(
        manifest_rows(dir.path()),
        [
            row("pic-1", "pic-1.webp", Kind::Webp),
            row("pic", "pic.webp", Kind::Webp)
        ]
    );
}

#[test]
fn small_gifs_and_webps_are_registered_without_any_rewrite() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("square.gif"), dir.path().join("small.gif")).unwrap();
    fs::copy(fixture("still.webp"), dir.path().join("still.webp")).unwrap();
    set_mtime(&dir.path().join("small.gif"), 100);
    set_mtime(&dir.path().join("still.webp"), 100);
    let runner = Arc::new(FakeRunner::default());

    let state = start_with(config.path(), library_in(dir.path()), runner.clone());

    assert_eq!(runner.calls(), 0);
    assert!(
        state.optimise_queue.is_empty(),
        "nothing left in the background"
    );
    let modified = |name: &str| {
        fs::metadata(dir.path().join(name))
            .unwrap()
            .modified()
            .unwrap()
    };
    assert_eq!(
        modified("small.gif"),
        SystemTime::UNIX_EPOCH + Duration::from_secs(100)
    );
    assert_eq!(
        modified("still.webp"),
        SystemTime::UNIX_EPOCH + Duration::from_secs(100)
    );
    assert_eq!(
        manifest_rows(dir.path()),
        [
            row("small", "small.gif", Kind::Gif),
            row("still", "still.webp", Kind::Webp)
        ]
    );
    assert!(
        library_in(dir.path())
            .entries()
            .iter()
            .all(|entry| !entry.compression_failed)
    );
}

#[test]
fn a_failed_compression_keeps_the_original_bytes_and_registers_the_file() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let runner = Arc::new(FakeRunner::failing());

    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        runner.clone(),
    ));
    settle(&mut runtime);

    assert_eq!(runner.calls(), 1);
    assert_eq!(
        fs::read(dir.path().join("big.gif")).unwrap(),
        big_gif_bytes()
    );
    assert_eq!(dir_files(dir.path()), ["big.gif"]);
    assert_eq!(
        manifest_rows(dir.path()),
        [row("big", "big.gif", Kind::Gif)]
    );
    assert!(library_in(dir.path()).entries()[0].compression_failed);
}

#[test]
fn an_unconvertible_picture_is_left_untouched_and_not_retried() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("pixel.png"), dir.path().join("bad.png")).unwrap();
    let runner = Arc::new(FakeRunner::failing());

    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        runner.clone(),
    ));
    settle(&mut runtime);
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(runner.calls(), 1, "tried once in this run");
    assert_eq!(
        fs::read(dir.path().join("bad.png")).unwrap(),
        fs::read(fixture("pixel.png")).unwrap()
    );
    assert_eq!(dir_files(dir.path()), ["bad.png"]);
    assert!(manifest_rows(dir.path()).is_empty());
    assert_eq!(footer_text(&runtime), home_hints(&runtime));
}

#[test]
fn new_files_end_newest_mtime_first_even_when_an_older_one_needs_compressing() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("old.gif"), big_gif_bytes()).unwrap();
    write_gif(&dir.path().join("new.gif"));
    write_gif(&dir.path().join("tie.gif"));
    set_mtime(&dir.path().join("old.gif"), 100);
    set_mtime(&dir.path().join("new.gif"), 200);
    set_mtime(&dir.path().join("tie.gif"), 200);

    let mut runtime = render(start(config.path(), library_in(dir.path())));
    settle(&mut runtime);

    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["new", "tie", "old"]);
    let on_disk: Vec<String> = manifest_rows(dir.path())
        .into_iter()
        .map(|row| row.0)
        .collect();
    assert_eq!(on_disk, ["new", "tie", "old"]);
}

#[test]
fn the_existing_library_shows_at_once_with_the_optimising_count_in_the_footer() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    add_entry(dir.path(), "saved");
    fs::write(dir.path().join("one.gif"), big_gif_bytes()).unwrap();
    fs::write(dir.path().join("two.gif"), big_gif_bytes()).unwrap();
    set_mtime(&dir.path().join("one.gif"), 100);
    set_mtime(&dir.path().join("two.gif"), 200);
    let (runner, release) = FakeRunner::gated();
    let runner = Arc::new(runner);

    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        runner.clone(),
    ));

    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["saved"]);
    assert_eq!(footer_text(&runtime), "Optimising 2 new files…");

    wait_started(&runner);
    release.send(()).unwrap();
    for _ in 0..2000 {
        if runtime.state.optimise_queue.len() == 1 {
            break;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        footer_text(&runtime),
        "Optimising 1 new files…",
        "one wording for every count"
    );
    assert_eq!(
        runtime.state.items[0].id, "one",
        "a finished file shows at the front"
    );

    drop(release);
    settle(&mut runtime);
    assert_eq!(footer_text(&runtime), home_hints(&runtime));
}

#[test]
fn the_app_stays_usable_while_a_file_is_optimised() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    add_entry(dir.path(), "doomed");
    add_entry(dir.path(), "kept");
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let (runner, release) = FakeRunner::gated();
    let runner = Arc::new(runner);
    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        runner.clone(),
    ));
    wait_started(&runner);

    // The pipeline is blocked inside `magick`; frames must not wait for it.
    let before = Instant::now();
    press(&mut runtime, Action::MoveRight, 2);
    assert!(
        before.elapsed() < Duration::from_secs(2),
        "a frame waited for the pipeline: {:?}",
        before.elapsed()
    );
    assert_eq!(runtime.state.selected, 1);
    runtime.update(|state, _| {
        let library = state.library.as_mut().unwrap();
        library.delete("doomed", Kind::Gif).unwrap();
        library.rename("kept", Kind::Gif, "renamed").unwrap();
        app::refresh_home(state);
    });
    runtime.frame(1.0 / 60.0);

    release.send(()).unwrap();
    settle(&mut runtime);

    assert_eq!(
        manifest_rows(dir.path()),
        [
            row("big", "big.gif", Kind::Gif),
            row("renamed", "renamed.gif", Kind::Gif)
        ]
    );
}

#[test]
fn the_selected_item_stays_selected_when_a_file_lands_in_front() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    add_entry(dir.path(), "first");
    add_entry(dir.path(), "second");
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let (runner, release) = FakeRunner::gated();
    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        Arc::new(runner),
    ));
    runtime.update(|state, _| state.selected = 1);
    runtime.frame(1.0 / 60.0);
    let selected = runtime.state.visible_items()[1].id.clone();

    release.send(()).unwrap();
    settle(&mut runtime);

    assert_eq!(runtime.state.items[0].id, "big");
    assert_eq!(
        runtime.state.visible_items()[runtime.state.selected].id,
        selected
    );
}

#[test]
fn a_file_unfinished_at_exit_is_picked_up_by_the_next_startup() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();

    // No frame runs, so the background pipeline never finishes: the app "closed" mid-way.
    let state = start(config.path(), library_in(dir.path()));
    assert_eq!(state.optimise_queue.len(), 1);
    drop(state);
    assert!(
        manifest_rows(dir.path()).is_empty(),
        "not registered before it is optimised"
    );
    assert_eq!(
        fs::read(dir.path().join("big.gif")).unwrap(),
        big_gif_bytes()
    );

    let mut runtime = render(start(config.path(), library_in(dir.path())));
    settle(&mut runtime);

    assert_eq!(
        manifest_rows(dir.path()),
        [row("big", "big.gif", Kind::Gif)]
    );
}

#[cfg(unix)]
#[test]
fn a_replacement_that_cannot_be_fully_written_leaves_the_original_intact() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.gif");
    fs::write(&path, big_gif_bytes()).unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let found = library.scan().unwrap();
    assert_eq!(found, [path.clone()]);
    let prepared = library::prepare_file(dir.path(), &FakeRunner::default(), &path, true).unwrap();
    let manifest_before = fs::read(dir.path().join(MANIFEST_NAME)).unwrap();

    // The file itself stays writable; only a temp beside it cannot be created.
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = library.adopt(&path, Some(prepared));
    let bytes = fs::read(&path).unwrap();
    let files = dir_files(dir.path());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

    assert!(
        matches!(
            &result,
            Err(library::SaveError::Library(library::LibraryError::Io { path: failed, .. }))
                if failed == &path
        ),
        "{result:?}"
    );
    assert_eq!(bytes, big_gif_bytes(), "the original bytes are intact");
    assert_eq!(files, ["big.gif"], "no temp file left behind");
    assert_eq!(
        fs::read(dir.path().join(MANIFEST_NAME)).unwrap(),
        manifest_before
    );
    assert!(library.entries().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_replacement_that_cannot_be_written_leaves_the_original_intact() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.gif");
    fs::write(&path, big_gif_bytes()).unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let found = library.scan().unwrap();
    assert_eq!(found, [path.clone()]);
    let prepared = library::prepare_file(dir.path(), &FakeRunner::default(), &path, true).unwrap();
    let manifest_before = fs::read(dir.path().join(MANIFEST_NAME)).unwrap();

    // An exclusive open makes the rename over the original fail on Windows.
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let result = library.adopt(&path, Some(prepared));
    drop(_held);
    let bytes = fs::read(&path).unwrap();
    let files = dir_files(dir.path());

    assert!(
        matches!(
            &result,
            Err(library::SaveError::Library(library::LibraryError::Io { path: failed, .. }))
                if failed == &path
        ),
        "{result:?}"
    );
    assert_eq!(bytes, big_gif_bytes(), "the original bytes are intact");
    assert_eq!(files, ["big.gif"], "no temp file left behind");
    assert_eq!(
        fs::read(dir.path().join(MANIFEST_NAME)).unwrap(),
        manifest_before
    );
    assert!(library.entries().is_empty());
}

#[test]
fn other_footer_messages_take_precedence_over_the_optimising_count() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    add_entry(dir.path(), "saved");
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let (runner, _release) = FakeRunner::gated();
    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        Arc::new(runner),
    ));
    assert!(footer_text(&runtime).starts_with("Optimising "));

    let combo = runtime.state.config.keybinds.get(Action::Delete)[0].clone();
    press(&mut runtime, Action::Delete, 1);

    assert_eq!(
        footer_text(&runtime),
        format!("{} {}", combo.render(), app::STATUS_DELETE_ARMED)
    );
}

#[test]
fn a_file_finishing_while_klipy_results_show_leaves_the_results_grid() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    add_entry(dir.path(), "saved");
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let (runner, release) = FakeRunner::gated();
    let mut runtime = render(start_with(
        config.path(),
        library_in(dir.path()),
        Arc::new(runner),
    ));
    let result = gif_search::klipy::GifResult {
        id: "klipy".to_string(),
        title: "Klipy".to_string(),
        ..Default::default()
    };
    runtime.update(|state, _| {
        state.mode = app::Mode::Search;
        state.query = rune::TextEdit::new("cats");
        state.search_query = "cats".to_string();
        state.items = vec![result.clone()];
    });
    runtime.frame(1.0 / 60.0);

    release.send(()).unwrap();
    settle(&mut runtime);

    assert_eq!(runtime.state.mode, app::Mode::Search);
    assert_eq!(runtime.state.items, [result]);
    assert_eq!(
        manifest_rows(dir.path())[0],
        row("big", "big.gif", Kind::Gif),
        "the file was adopted"
    );
}

#[test]
fn the_background_optimisation_wakes_the_app_when_it_finishes() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("big.gif"), big_gif_bytes()).unwrap();
    let mut state = start(config.path(), library_in(dir.path()));
    let woken = Arc::new(AtomicBool::new(false));
    let flag = woken.clone();
    app::setup(
        &mut state,
        Arc::new(move || flag.store(true, Ordering::SeqCst)),
    );
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.poll = Some(app::poll);
    // The library is empty, so no cell decode can call the waker; only the pipeline can.
    runtime.frame(0.0);

    let deadline = Instant::now() + Duration::from_secs(5);
    while !woken.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the pipeline never woke the app");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_conversion_interrupted_before_its_rename_is_finished_by_the_next_startup() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    // The converted WebP was written over the original, and the app quit before the move.
    fs::write(dir.path().join("pic.png"), CONVERTED).unwrap();

    let mut runtime = render(start(config.path(), library_in(dir.path())));
    settle(&mut runtime);

    assert_eq!(dir_files(dir.path()), ["pic.webp"], "no duplicate");
    assert_eq!(fs::read(dir.path().join("pic.webp")).unwrap(), CONVERTED);
    assert_eq!(
        manifest_rows(dir.path()),
        [row("pic", "pic.webp", Kind::Webp)]
    );
}

#[cfg(unix)]
#[test]
fn a_png_replacement_that_cannot_be_fully_written_leaves_the_original_intact() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pic.png");
    fs::copy(fixture("pixel.png"), &path).unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    assert_eq!(library.scan().unwrap(), [path.clone()]);
    let prepared = library::prepare_file(dir.path(), &FakeRunner::default(), &path, true).unwrap();
    let manifest_before = fs::read(dir.path().join(MANIFEST_NAME)).unwrap();

    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = library.adopt(&path, Some(prepared));
    let bytes = fs::read(&path).unwrap();
    let files = dir_files(dir.path());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

    assert!(
        matches!(
            &result,
            Err(library::SaveError::Library(library::LibraryError::Io { path: failed, .. }))
                if failed == &path
        ),
        "{result:?}"
    );
    assert_eq!(bytes, fs::read(fixture("pixel.png")).unwrap());
    assert_eq!(files, ["pic.png"], "no WebP or temp file left behind");
    assert_eq!(
        fs::read(dir.path().join(MANIFEST_NAME)).unwrap(),
        manifest_before
    );
    assert!(library.entries().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_png_replacement_that_cannot_be_written_leaves_the_original_intact() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pic.png");
    fs::copy(fixture("pixel.png"), &path).unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    assert_eq!(library.scan().unwrap(), [path.clone()]);
    let prepared = library::prepare_file(dir.path(), &FakeRunner::default(), &path, true).unwrap();
    let manifest_before = fs::read(dir.path().join(MANIFEST_NAME)).unwrap();

    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let result = library.adopt(&path, Some(prepared));
    drop(_held);
    let bytes = fs::read(&path).unwrap();
    let files = dir_files(dir.path());

    assert!(
        matches!(
            &result,
            Err(library::SaveError::Library(library::LibraryError::Io { path: failed, .. }))
                if failed == &path
        ),
        "{result:?}"
    );
    assert_eq!(bytes, fs::read(fixture("pixel.png")).unwrap());
    assert_eq!(files, ["pic.png"], "no WebP or temp file left behind");
    assert_eq!(
        fs::read(dir.path().join(MANIFEST_NAME)).unwrap(),
        manifest_before
    );
    assert!(library.entries().is_empty());
}

#[test]
fn temp_files_of_an_earlier_run_are_removed_and_nothing_else() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let me = std::process::id();
    let other = me.wrapping_add(1);
    let stale = [
        format!(".gif-search-{other}.3.compressed.gif"),
        format!(".gif-search-{other}.4.big.gif.tmp"),
        format!(".gif-search-{other}.5.manifest.json.tmp"),
    ];
    let kept = [
        format!(".gif-search-{me}.6.gif"),
        format!(".gif-search-{me}.7.big.gif.tmp"),
        ".directory".to_string(),
        ".notes.tmp".to_string(),
        // Shaped like the old `.<name>.<pid>.<n>.tmp` temps, but a user's file.
        format!(".notes.{other}.1.tmp"),
    ];
    for name in stale.iter().chain(&kept) {
        fs::write(dir.path().join(name), b"temp").unwrap();
    }
    fs::create_dir(dir.path().join(".stfolder")).unwrap();

    start(config.path(), library_in(dir.path()));

    let mut expected: Vec<String> = kept.to_vec();
    expected.push(".stfolder".to_string());
    expected.sort();
    assert_eq!(dir_files(dir.path()), expected);
}

#[test]
fn a_copied_in_file_never_duplicates_an_existing_id() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("cat.gif"));
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes(
            "cat",
            "cat",
            Kind::Gif,
            0,
            0,
            library::Source::Import,
            1,
            false,
            &fs::read(fixture("square.gif")).unwrap(),
        )
        .unwrap();
    assert_eq!(
        entry.file, "cat-1.gif",
        "the id `cat` is stored as cat-1.gif"
    );
    drop(library);

    start(config.path(), library_in(dir.path()));

    assert_eq!(
        manifest_rows(dir.path()),
        [
            row("cat-1", "cat.gif", Kind::Gif),
            row("cat", "cat-1.gif", Kind::Gif)
        ]
    );
}

#[test]
fn a_failed_manifest_save_while_adopting_leaves_memory_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cat.gif");
    write_gif(&path);
    let mut library = Library::open(dir.path()).unwrap();
    assert_eq!(library.scan().unwrap(), [path.clone()]);
    let manifest = dir.path().join(MANIFEST_NAME);
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();

    let error = library.adopt(&path, None).unwrap_err();

    assert!(error.to_string().contains(MANIFEST_NAME), "{error}");
    assert!(library.entries().is_empty(), "no in-memory entry");
    assert_eq!(
        fs::read(&path).unwrap(),
        fs::read(fixture("square.gif")).unwrap()
    );
}

#[test]
fn a_gif_of_exactly_the_limit_is_not_rewritten_and_one_byte_over_is() {
    let dir = tempfile::tempdir().unwrap();
    for (len, rewritten) in [(MAX_GIF_BYTES, false), (MAX_GIF_BYTES + 1, true)] {
        let path = dir.path().join(format!("{len}.gif"));
        let mut bytes = fs::read(fixture("square.gif")).unwrap();
        bytes.resize(len as usize, 0xff);
        fs::write(&path, &bytes).unwrap();
        let runner = FakeRunner::default();

        assert_eq!(library::needs_rewrite(&path), rewritten, "{len} bytes");
        library::prepare_file(dir.path(), &runner, &path, true).unwrap();
        assert_eq!(runner.calls(), usize::from(rewritten), "{len} bytes");
    }
}
