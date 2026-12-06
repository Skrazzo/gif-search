//! Copy and copy-once wiring: configured bindings, library, clipboard and statuses.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::clipboard::{Clipboard, ClipboardError, FakeClipboard};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Media, Page};
use gif_search::library::{Kind, Library, MANIFEST_NAME, MAX_GIF_BYTES, Source};
use gif_search::ui::footer;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

struct FakeSource {
    downloads: RefCell<Vec<String>>,
    response: RefCell<Result<Vec<u8>, KlipyError>>,
}

impl FakeSource {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Ok(bytes)),
        }
    }

    fn failing(error: KlipyError) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Err(error)),
        }
    }
}

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.downloads.borrow_mut().push(url.to_string());
        self.response.borrow().clone()
    }
}

#[derive(Clone)]
enum ActionKind {
    Write(Vec<u8>),
    Fail(CommandError),
}

struct TestRunner {
    calls: Mutex<Vec<(String, Vec<String>)>>,
    action: Mutex<ActionKind>,
}

impl TestRunner {
    fn new(action: ActionKind) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            action: Mutex::new(action),
        })
    }
}

impl CommandRunner for TestRunner {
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
        match self.action.lock().unwrap().clone() {
            ActionKind::Write(bytes) => {
                fs::write(args.last().expect("output path"), bytes).unwrap();
                Ok(())
            }
            ActionKind::Fail(error) => Err(error),
        }
    }
}

fn search_result(id: &str) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: id.to_string(),
        copy: Media {
            url: format!("https://example.test/{id}.gif"),
            width: 320,
            height: 200,
            ..Default::default()
        },
        ..GifResult::default()
    }
}

fn library_item(library: &Library, id: &str) -> GifResult {
    let entry = library.find(id, Kind::Gif).expect("library entry");
    GifResult {
        id: entry.id.clone(),
        title: entry.title.clone(),
        file: Some(library.path_for(entry)),
        kind: Some(Kind::Gif),
        copy: Media::default(),
        thumb: Media::default(),
        compression_failed: false,
    }
}

fn state(
    items: Vec<GifResult>,
    library: Library,
    source: Rc<FakeSource>,
    clipboard: Rc<FakeClipboard>,
    runner: Arc<TestRunner>,
    copy_once_dir: PathBuf,
) -> AppState {
    AppState {
        items,
        mode: Mode::Search,
        query: rune::TextEdit::new("test"),
        search_query: "test".to_string(),
        source: source as Rc<dyn GifSource>,
        clipboard: clipboard as Rc<dyn Clipboard>,
        runner: runner as Arc<dyn CommandRunner + Send + Sync>,
        library: Some(library),
        copy_once_dir,
        clock: Rc::new(|| 1_000),
        initial_focus: false,
        ..AppState::default()
    }
}

fn runtime(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.update(|state, _tx| state.initial_focus = false);
    runtime.frame(0.0);
    runtime
}

fn key_event(combo: &Combo) -> KeyEvent {
    let key = match combo.key {
        ComboKey::Text(character) => Key::Text(character.to_string()),
        ComboKey::Enter => Key::Enter,
        ComboKey::Escape => Key::Escape,
        ComboKey::Left => Key::Left,
        ComboKey::Right => Key::Right,
        ComboKey::Up => Key::Up,
        ComboKey::Down => Key::Down,
    };
    KeyEvent {
        key,
        mods: Mods {
            ctrl: combo.ctrl,
            cmd: combo.cmd,
            shift: combo.shift,
            alt: combo.alt,
            ..Mods::default()
        },
    }
}

fn press(runtime: &mut Runtime<AppState>, action: Action) {
    let combo = runtime.state.config.keybinds.get(action)[0].clone();
    runtime.key(key_event(&combo));
    runtime.frame(1.0 / 60.0);
}

fn execute(runtime: &mut Runtime<AppState>) {
    runtime.frame(1.0 / 60.0);
}

fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .expect("footer hints")
}

fn library_dir(library: &Library) -> PathBuf {
    library.dir().to_path_buf()
}

#[test]
fn copy_downloads_saves_copies_and_closes() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let source = Rc::new(FakeSource::new(b"gif bytes".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        library,
        source.clone(),
        clipboard.clone(),
        runner,
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::Copy);
    assert_eq!(
        footer_text(&runtime),
        app::STATUS_COPYING_GIF,
        "status paints before the request runs"
    );
    assert!(source.downloads.borrow().is_empty());
    assert!(clipboard.calls().is_empty());

    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED);
    let calls = clipboard.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with(library_dir(runtime.state.library.as_ref().unwrap())));
    assert!(calls[0].is_file());
    assert_eq!(*source.downloads.borrow(), ["https://example.test/cat.gif"]);
    assert!(runtime.state.quit_requested);
    assert!(
        runtime
            .state
            .library
            .as_ref()
            .unwrap()
            .find("cat", Kind::Gif)
            .is_some()
    );
}

#[test]
fn copy_on_an_already_library_item_is_instant_and_bumps_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let bytes = b"cached".to_vec();
    library
        .add_bytes(
            "cached",
            "Cached",
            Kind::Gif,
            10,
            10,
            Source::Remote,
            1,
            false,
            &bytes,
        )
        .unwrap();
    library
        .add_bytes(
            "other",
            "Other",
            Kind::Gif,
            10,
            10,
            Source::Remote,
            2,
            false,
            b"x",
        )
        .unwrap();
    let item = library_item(&library, "cached");
    let source = Rc::new(FakeSource::new(b"unused".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let copy_once = dir.path().join("copy-once");
    let mut runtime = runtime(state(
        vec![item],
        library,
        source.clone(),
        clipboard.clone(),
        runner,
        copy_once,
    ));

    press(&mut runtime, Action::Copy);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED);
    assert!(source.downloads.borrow().is_empty());
    assert_eq!(
        clipboard.calls(),
        [runtime.state.library.as_ref().unwrap().path_for(
            runtime
                .state
                .library
                .as_ref()
                .unwrap()
                .entries()
                .first()
                .unwrap()
        )]
    );
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries()[0].id,
        "cached"
    );
}

#[test]
fn copy_once_writes_only_to_the_temp_directory() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let copy_once = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::new(b"gif bytes".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        library,
        source,
        clipboard.clone(),
        runner,
        copy_once.path().to_path_buf(),
    ));

    press(&mut runtime, Action::CopyOnce);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED_ONCE);
    let calls = clipboard.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with(copy_once.path()));
    assert!(calls[0].is_file());
    assert!(
        runtime.state.library.as_ref().unwrap().entries().is_empty(),
        "copy-once never touches the library"
    );
    assert!(
        gif_search::library::Manifest::load(&dir.path().join("manifest.json"))
            .unwrap()
            .entries
            .is_empty(),
        "the library manifest stays empty"
    );
}

#[test]
fn copy_once_compresses_a_large_gif_inside_the_temp_directory_only() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let copy_once = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::new(vec![b'x'; MAX_GIF_BYTES as usize + 1]));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(b"compressed".to_vec()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        library,
        source,
        clipboard.clone(),
        runner.clone(),
        copy_once.path().to_path_buf(),
    ));

    press(&mut runtime, Action::CopyOnce);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED_ONCE);
    let magick = runner.calls.lock().unwrap().clone();
    assert_eq!(magick.len(), 1, "compression ran once");
    let args = &magick[0].1;
    assert!(
        Path::new(&args[0]).starts_with(copy_once.path()),
        "{args:?}"
    );
    assert!(
        Path::new(args.last().unwrap()).starts_with(copy_once.path()),
        "{args:?}"
    );
    let copied = clipboard.calls();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].starts_with(copy_once.path()));
    assert_eq!(fs::read(&copied[0]).unwrap(), b"compressed");
    let in_library: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name != MANIFEST_NAME)
        .collect();
    assert!(in_library.is_empty(), "library untouched: {in_library:?}");
    assert!(runtime.state.library.as_ref().unwrap().entries().is_empty());
}

#[test]
fn copy_once_on_a_library_item_behaves_like_a_normal_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "cached",
            "Cached",
            Kind::Gif,
            10,
            10,
            Source::Remote,
            1,
            false,
            b"x",
        )
        .unwrap();
    let item = library_item(&library, "cached");
    let source = Rc::new(FakeSource::new(b"unused".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let copy_once = dir.path().join("copy-once");
    let mut runtime = runtime(state(
        vec![item],
        library,
        source.clone(),
        clipboard.clone(),
        runner,
        copy_once,
    ));

    press(&mut runtime, Action::CopyOnce);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED);
    assert!(source.downloads.borrow().is_empty());
    assert!(clipboard.calls()[0].starts_with(library_dir(runtime.state.library.as_ref().unwrap())));
}

#[test]
fn a_download_failure_keeps_the_selection_and_shows_a_readable_error() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let source = Rc::new(FakeSource::failing(KlipyError::message("network down")));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat"), search_result("dog")],
        library,
        source,
        clipboard.clone(),
        runner,
        dir.path().join("copy-once"),
    ));
    runtime.update(|state, _| state.selected = 1);
    runtime.frame(0.0);

    press(&mut runtime, Action::Copy);
    execute(&mut runtime);

    let status = footer_text(&runtime);
    assert!(status.contains("network down"), "{status}");
    assert!(!runtime.state.quit_requested);
    assert_eq!(runtime.state.selected, 1);
    assert!(clipboard.calls().is_empty());
}

#[test]
fn a_clipboard_failure_names_the_tool_and_removes_the_copy_once_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let copy_once = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::new(b"gif bytes".to_vec()));
    let clipboard = Rc::new(FakeClipboard::failing(ClipboardError::Missing {
        tool: "wl-copy".to_string(),
    }));
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        library,
        source,
        clipboard,
        runner,
        copy_once.path().to_path_buf(),
    ));

    press(&mut runtime, Action::CopyOnce);
    execute(&mut runtime);

    let status = footer_text(&runtime);
    assert!(status.contains("wl-copy"), "{status}");
    assert!(!runtime.state.quit_requested);
    let leftovers: Vec<_> = fs::read_dir(copy_once.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(
        leftovers.is_empty(),
        "no orphan copy-once file: {leftovers:?}"
    );
}

#[test]
fn a_magick_failure_still_copies_the_uncompressed_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let original = vec![b'x'; MAX_GIF_BYTES as usize + 1];
    let source = Rc::new(FakeSource::new(original.clone()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Fail(CommandError::Failed {
        program: "magick".to_string(),
        status: 1,
        stderr: "no decode delegate".to_string(),
    }));
    let mut runtime = runtime(state(
        vec![search_result("large")],
        library,
        source,
        clipboard.clone(),
        runner,
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::Copy);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_GIF_COPIED);
    let path = &clipboard.calls()[0];
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn a_failure_status_reverts_to_the_hints_after_its_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let source = Rc::new(FakeSource::failing(KlipyError::message("boom")));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        library,
        source,
        clipboard,
        runner,
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::Copy);
    execute(&mut runtime);
    assert!(footer_text(&runtime).contains("boom"));

    runtime.frame(1.0);
    assert!(
        footer_text(&runtime).contains("boom"),
        "the failure stays visible for more than a frame"
    );

    runtime.frame(6.0);
    runtime.frame(1.0 / 60.0);

    let hints = footer::hints(&runtime.state.config.keybinds, footer::Screen::Search);
    assert_eq!(footer_text(&runtime), hints);
}
