//! Import pipeline: one file per tick, copies only, compression and WebP rules, skips.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use gif_search::app::{
    self, AppState, Mode, STATUS_IMPORTED, STATUS_IMPORTING, StartOptions, view,
};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::keybinds::Action;
use gif_search::klipy::{GifSource, KlipyError, Page};
use gif_search::library::{Kind, Library, MAX_GIF_BYTES};
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct FakeSource;

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }
}

#[derive(Default)]
struct FakeRunner {
    calls: Mutex<Vec<(String, Vec<String>)>>,
    fail: AtomicBool,
    webp: Vec<u8>,
    gif: Vec<u8>,
}

impl FakeRunner {
    fn with_outputs() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            fail: AtomicBool::new(false),
            webp: fs::read(fixture("still.webp")).unwrap(),
            gif: fs::read(fixture("square.gif")).unwrap(),
        }
    }

    fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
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
        self.calls
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec()));
        if self.fail.load(Ordering::SeqCst) {
            return Err(CommandError::Failed {
                program: program.to_string(),
                status: 1,
                stderr: "boom".to_string(),
            });
        }
        let output = PathBuf::from(args.last().expect("output argument"));
        let bytes = if output
            .extension()
            .is_some_and(|extension| extension == "webp")
        {
            &self.webp
        } else {
            &self.gif
        };
        fs::write(output, bytes).unwrap();
        Ok(())
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn requirements() -> RequirementsEnv {
    RequirementsEnv {
        os: Os::Linux,
        session: Session::Wayland,
        path: vec![PathBuf::from("/usr/bin")],
        is_executable: Box::new(|_| true),
    }
}

fn start(dir: &Path, runner: Arc<FakeRunner>) -> AppState {
    let config = dir.join("config.toml");
    fs::write(&config, "api_key = \"test-key\"\n").unwrap();
    let home = dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();
    let source: Rc<dyn GifSource> = Rc::new(FakeSource);
    let library = Library::open(dir.join("library")).unwrap();
    let runner: Arc<dyn CommandRunner + Send + Sync> = runner;

    app::start(StartOptions {
        config_path: &config,
        env: &env,
        requirements: &requirements,
        command: gif_search::cli::Command::Home,
        source: Some(source),
        library: Some(library),
        clipboard: None,
        runner: Some(runner),
        copy_once_dir: None,
        clock: None,
    })
}

fn render(mut state: AppState) -> Runtime<AppState> {
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

fn advance(runtime: &mut Runtime<AppState>, frames: usize) {
    for _ in 0..frames {
        runtime.frame(1.0 / 60.0);
    }
}

fn open_import(runtime: &mut Runtime<AppState>) {
    let combo = runtime.state.config.keybinds.get(Action::Import)[0].clone();
    let key = match combo.key {
        gif_search::keybinds::ComboKey::Text(character) => Key::Text(character.to_string()),
        other => panic!("unexpected import binding {other:?}"),
    };
    runtime.key(KeyEvent {
        key,
        mods: Mods {
            ctrl: combo.ctrl,
            cmd: combo.cmd,
            shift: combo.shift,
            alt: combo.alt,
            ..Mods::default()
        },
    });
    advance(runtime, 2);
    assert_eq!(runtime.state.mode, Mode::Import);
}

fn queue(runtime: &mut Runtime<AppState>, paths: &[PathBuf]) {
    runtime.update(|state, _| state.add_import_files(paths));
    advance(runtime, 2);
}

fn run_batch(runtime: &mut Runtime<AppState>) {
    runtime.update(|state, _| state.start_import());
    for _ in 0..20 {
        if !runtime.state.import_running {
            break;
        }
        runtime.frame(1.0 / 60.0);
    }
}

fn library_entry(runtime: &Runtime<AppState>, index: usize) -> gif_search::library::Entry {
    runtime.state.library.as_ref().unwrap().entries()[index].clone()
}

fn imported_bytes(runtime: &Runtime<AppState>, entry: &gif_search::library::Entry) -> Vec<u8> {
    fs::read(runtime.state.library.as_ref().unwrap().path_for(entry)).unwrap()
}

#[test]
fn a_small_gif_is_copied_byte_for_byte_without_magick() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("small.gif");
    fs::copy(fixture("square.gif"), &gif).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif.clone()]);
    assert!(runtime.state.import_compress, "compress is on by default");

    run_batch(&mut runtime);

    assert_eq!(runner.calls(), 0, "a small GIF is not re-compressed");
    let entry = library_entry(&runtime, 0);
    assert_eq!(entry.kind, Kind::Gif);
    assert!(!entry.compression_failed);
    assert_eq!(imported_bytes(&runtime, &entry), fs::read(&gif).unwrap());
}

#[test]
fn a_large_gif_is_compressed_once_and_the_result_is_imported() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("large.gif");
    let mut bytes = fs::read(fixture("square.gif")).unwrap();
    bytes.resize(MAX_GIF_BYTES as usize + 1, 0);
    fs::write(&gif, &bytes).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let compressed = runner.gif.clone();
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif.clone()]);

    run_batch(&mut runtime);

    assert_eq!(runner.calls(), 1, "one compression call");
    let entry = library_entry(&runtime, 0);
    assert_eq!(entry.kind, Kind::Gif);
    assert!(!entry.compression_failed);
    assert_eq!(
        imported_bytes(&runtime, &entry),
        compressed,
        "the compressed result is stored"
    );
    assert_eq!(fs::read(&gif).unwrap(), bytes, "the original is untouched");
}

#[test]
fn a_large_gif_without_compress_is_copied_as_is() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("large.gif");
    let mut bytes = fs::read(fixture("square.gif")).unwrap();
    bytes.resize(MAX_GIF_BYTES as usize + 1, 0);
    fs::write(&gif, &bytes).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    runtime.update(|state, _| state.import_compress = false);
    queue(&mut runtime, &[gif.clone()]);

    run_batch(&mut runtime);

    assert_eq!(runner.calls(), 0);
    assert_eq!(imported_bytes(&runtime, &library_entry(&runtime, 0)), bytes);
    assert!(
        !library_entry(&runtime, 0).compression_failed,
        "compression never ran, so it did not fail"
    );
}

#[test]
fn a_large_gif_whose_compression_fails_is_imported_as_is_and_flagged() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("large.gif");
    let mut bytes = fs::read(fixture("square.gif")).unwrap();
    bytes.resize(MAX_GIF_BYTES as usize + 1, 0);
    fs::write(&gif, &bytes).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    runner.fail.store(true, Ordering::SeqCst);
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif.clone()]);

    run_batch(&mut runtime);

    assert_eq!(runner.calls(), 1, "under the strong threshold: one pass");
    assert_eq!(imported_bytes(&runtime, &library_entry(&runtime, 0)), bytes);
    let reopened = Library::open(dir.path().join("library")).unwrap();
    assert!(reopened.entries()[0].compression_failed);
}

#[test]
fn png_and_jpeg_become_native_size_webp_and_the_originals_stay() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let png = files.join("photo.png");
    let jpeg = files.join("picture.jpg");
    fs::copy(fixture("pixel.png"), &png).unwrap();
    fs::copy(fixture("pixel.jpg"), &jpeg).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let expected = runner.webp.clone();
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[png.clone(), jpeg.clone()]);

    run_batch(&mut runtime);

    assert_eq!(runner.calls(), 2, "one magick call per picture");
    for args in runner.calls.lock().unwrap().iter().map(|(_, args)| args) {
        assert!(args[0].ends_with("[0]"), "only the first frame: {args:?}");
        assert!(!args.iter().any(|arg| arg == "-resize"), "native size");
    }
    for index in 0..2 {
        let entry = library_entry(&runtime, index);
        assert_eq!(entry.kind, Kind::Webp);
        assert_eq!(imported_bytes(&runtime, &entry), expected);
        assert!(!entry.compression_failed);
    }
    assert!(png.exists(), "the PNG original stays");
    assert!(jpeg.exists(), "the JPEG original stays");
}

#[test]
fn undecodable_files_are_skipped_and_the_batch_continues() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let good = files.join("good.gif");
    let bad = files.join("bad.gif");
    fs::copy(fixture("square.gif"), &good).unwrap();
    fs::write(&bad, b"definitely not an image").unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[bad, good.clone()]);

    run_batch(&mut runtime);

    assert_eq!(
        runtime.state.import_skipped, 1,
        "the undecodable file is counted"
    );
    assert_eq!(runtime.state.mode, Mode::Home);
    let library = runtime.state.library.as_ref().unwrap();
    assert_eq!(library.entries().len(), 1, "the good file still imported");
    assert_eq!(library.entries()[0].id, "good");
}

#[test]
fn a_failed_conversion_is_skipped_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let png = files.join("photo.png");
    fs::copy(fixture("pixel.png"), &png).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    runner.fail.store(true, Ordering::SeqCst);
    let mut runtime = render(start(dir.path(), runner.clone()));
    open_import(&mut runtime);
    queue(&mut runtime, &[png]);

    run_batch(&mut runtime);

    assert_eq!(runtime.state.import_skipped, 1);
    assert_eq!(runtime.state.library.as_ref().unwrap().entries().len(), 0);
    assert!(
        runtime
            .state
            .status
            .as_deref()
            .is_some_and(|status| status.contains('0')),
        "the finish status reports nothing imported: {:?}",
        runtime.state.status
    );
}

#[test]
fn two_files_with_the_same_name_get_a_numeric_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let first_dir = dir.path().join("one");
    let second_dir = dir.path().join("two");
    fs::create_dir_all(&first_dir).unwrap();
    fs::create_dir_all(&second_dir).unwrap();
    let first = first_dir.join("cat.gif");
    let second = second_dir.join("cat.gif");
    fs::copy(fixture("square.gif"), &first).unwrap();
    fs::copy(fixture("wide.gif"), &second).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &[first.clone(), second.clone()]);

    run_batch(&mut runtime);

    let library = runtime.state.library.as_ref().unwrap();
    assert_eq!(library.entries().len(), 2);
    let files: Vec<&str> = library
        .entries()
        .iter()
        .map(|entry| entry.file.as_str())
        .collect();
    assert!(files.contains(&"cat.gif"), "{files:?}");
    assert!(files.contains(&"cat-1.gif"), "{files:?}");
    assert_eq!(
        fs::read(library.dir().join("cat.gif")).unwrap(),
        fs::read(&first).unwrap()
    );
    assert_eq!(
        fs::read(library.dir().join("cat-1.gif")).unwrap(),
        fs::read(&second).unwrap()
    );
}

#[test]
fn progress_reports_after_each_file_and_the_footer_paints_it() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let paths: Vec<PathBuf> = ["a.gif", "b.gif", "c.gif"]
        .into_iter()
        .map(|name| {
            let path = files.join(name);
            fs::copy(fixture("square.gif"), &path).unwrap();
            path
        })
        .collect();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &paths);

    runtime.update(|state, _| state.start_import());
    advance(&mut runtime, 1);
    assert_eq!(runtime.state.import_progress, Some((1, 3)));
    let footer = footer_text(&runtime);
    assert!(
        footer.contains(STATUS_IMPORTING) && footer.contains("1 / 3"),
        "the footer paints progress: {footer:?}"
    );

    advance(&mut runtime, 1);
    assert_eq!(runtime.state.import_progress, Some((2, 3)));
    advance(&mut runtime, 1);
    assert_eq!(runtime.state.import_progress, Some((3, 3)));

    advance(&mut runtime, 1);
    assert_eq!(runtime.state.import_progress, None, "no stale progress");
    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(
        footer_text(&runtime).contains(&format!("{STATUS_IMPORTED} 3")),
        "the finish status: {:?}",
        footer_text(&runtime)
    );
    assert_eq!(runtime.state.library.as_ref().unwrap().entries().len(), 3);
}

#[test]
fn a_single_file_batch_finishes_without_stale_progress() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("one.gif");
    fs::copy(fixture("square.gif"), &gif).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif]);

    run_batch(&mut runtime);

    assert!(!runtime.state.import_running);
    assert_eq!(runtime.state.import_progress, None);
    assert_eq!(runtime.state.mode, Mode::Home);
}

#[test]
fn originals_keep_their_bytes_and_mtime() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("kept.gif");
    let png = files.join("kept.png");
    fs::copy(fixture("square.gif"), &gif).unwrap();
    fs::copy(fixture("pixel.png"), &png).unwrap();
    let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&gif)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(stamp))
        .unwrap();
    fs::File::options()
        .write(true)
        .open(&png)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(stamp))
        .unwrap();
    let gif_bytes = fs::read(&gif).unwrap();
    let png_bytes = fs::read(&png).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif.clone(), png.clone()]);

    run_batch(&mut runtime);

    assert_eq!(fs::read(&gif).unwrap(), gif_bytes);
    assert_eq!(fs::read(&png).unwrap(), png_bytes);
    assert_eq!(fs::metadata(&gif).unwrap().modified().unwrap(), stamp);
    assert_eq!(fs::metadata(&png).unwrap().modified().unwrap(), stamp);
    let library = runtime.state.library.as_ref().unwrap();
    for entry in library.entries() {
        assert_ne!(
            library.path_for(entry),
            gif,
            "the library holds a copy, never the original"
        );
        assert_ne!(library.path_for(entry), png);
    }
}

#[test]
fn completion_returns_home_with_the_imported_items_first() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("old.gif")).unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let first = files.join("new1.gif");
    let second = files.join("new2.gif");
    fs::copy(fixture("square.gif"), &first).unwrap();
    fs::copy(fixture("square.gif"), &second).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &[first, second]);

    run_batch(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Home);
    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .take(2)
        .map(|item| item.id.as_str())
        .collect();
    assert!(ids.contains(&"new1") && ids.contains(&"new2"), "{ids:?}");
    assert_eq!(
        runtime.state.items.last().unwrap().id,
        "old",
        "the existing item follows the imports"
    );
}

#[test]
fn the_import_button_starts_the_batch() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = files.join("one.gif");
    fs::copy(fixture("square.gif"), &gif).unwrap();
    let runner = Arc::new(FakeRunner::with_outputs());
    let mut runtime = render(start(dir.path(), runner));
    open_import(&mut runtime);
    queue(&mut runtime, &[gif]);

    let (x, y) = runtime.find("import-start").expect("Import button");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(&mut runtime, 1);

    assert!(
        runtime.state.import_running || runtime.state.mode == Mode::Home,
        "the button starts the batch"
    );
}

fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .unwrap_or_default()
}
