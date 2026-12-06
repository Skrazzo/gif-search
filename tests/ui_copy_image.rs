//! First-frame WebP copies: arguments, variants, copy-once and failures.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::clipboard::{Clipboard, ClipboardError, FakeClipboard};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::imaging::WEBP_QUALITY;
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Media, Page};
use gif_search::library::{Entry, Kind, Library, Source};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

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

    fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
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

fn local_item(library: &Library, entry: &Entry) -> GifResult {
    GifResult {
        id: entry.id.clone(),
        title: entry.title.clone(),
        file: Some(library.path_for(entry)),
        kind: Some(entry.kind),
        copy: Media::default(),
        thumb: Media::default(),
        compression_failed: false,
    }
}

fn state(
    items: Vec<GifResult>,
    mode: Mode,
    library: Library,
    source: Rc<FakeSource>,
    clipboard: Rc<FakeClipboard>,
    runner: Arc<TestRunner>,
    copy_once_dir: PathBuf,
) -> AppState {
    AppState {
        items,
        mode,
        query: rune::TextEdit::new(if mode == Mode::Search { "test" } else { "" }),
        search_query: if mode == Mode::Search {
            "test".to_string()
        } else {
            String::new()
        },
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

#[test]
fn copy_image_creates_a_webp_variant_beside_the_gif() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "cat",
            "Cat",
            Kind::Gif,
            320,
            200,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    let webp_bytes = fs::read(fixture("still.webp")).unwrap();
    let source = Rc::new(FakeSource::new(b"source gif".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(webp_bytes.clone()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        Mode::Search,
        library,
        source.clone(),
        clipboard.clone(),
        runner.clone(),
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::CopyImage);
    assert_eq!(footer_text(&runtime), app::STATUS_CREATING_IMAGE);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_IMAGE_COPIED);
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "magick");
    let args = &calls[0].1;
    assert!(args[0].ends_with("[0]"), "{args:?}");
    assert_eq!(args[1], "-quality");
    assert_eq!(args[2], WEBP_QUALITY.to_string());
    assert!(args.last().unwrap().ends_with(".webp"));
    assert!(!args.iter().any(|arg| arg == "-resize"), "{args:?}");

    let copied = &clipboard.calls()[0];
    assert!(copied.starts_with(runtime.state.library.as_ref().unwrap().dir()));
    assert_eq!(fs::read(copied).unwrap(), webp_bytes);
    let library = runtime.state.library.as_ref().unwrap();
    assert!(library.find("cat", Kind::Gif).is_some());
    assert!(library.find("cat", Kind::Webp).is_some());
    assert!(runtime.state.quit_requested);

    // Both variants render as their own cells.
    let gif = library.find("cat", Kind::Gif).unwrap().clone();
    let webp = library.find("cat", Kind::Webp).unwrap().clone();
    let library_clone = library.clone();
    let items = vec![
        local_item(&library_clone, &gif),
        local_item(&library_clone, &webp),
    ];
    let mut second = Runtime::new(
        state(
            items,
            Mode::Home,
            library_clone,
            source,
            clipboard,
            runner,
            dir.path().join("copy-once"),
        ),
        view,
        app::WINDOW_SIZE,
        Env::new(true, 2.0),
    );
    second.frame(0.0);
    let keys: Vec<String> = second
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("cell-") && !key.ends_with("-image"))
        .collect();
    assert!(keys.contains(&"cell-cat-gif".to_string()), "{keys:?}");
    assert!(keys.contains(&"cell-cat-webp".to_string()), "{keys:?}");
}

#[test]
fn copy_image_once_stays_in_the_temp_directory() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let copy_once = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::new(b"source gif".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(fs::read(fixture("still.webp")).unwrap()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        Mode::Search,
        library,
        source,
        clipboard.clone(),
        runner,
        copy_once.path().to_path_buf(),
    ));

    press(&mut runtime, Action::CopyImageOnce);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_IMAGE_COPIED_ONCE);
    let path = &clipboard.calls()[0];
    assert!(path.starts_with(copy_once.path()));
    assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("webp"));
    assert!(runtime.state.library.as_ref().unwrap().entries().is_empty());
}

#[test]
fn copy_image_on_a_library_gif_creates_and_copies_a_webp() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let gif = library
        .add_bytes(
            "cat",
            "Cat",
            Kind::Gif,
            320,
            200,
            Source::Remote,
            1,
            false,
            b"gif bytes",
        )
        .unwrap();
    let webp_bytes = fs::read(fixture("still.webp")).unwrap();
    let source = Rc::new(FakeSource::new(b"unused".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(webp_bytes.clone()));
    let item = local_item(&library, &gif);
    let mut runtime = runtime(state(
        vec![item],
        Mode::Home,
        library,
        source.clone(),
        clipboard.clone(),
        runner.clone(),
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::CopyImage);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_IMAGE_COPIED);
    assert_eq!(runner.calls().len(), 1, "the GIF was encoded as an image");
    assert!(
        source.downloads.borrow().is_empty(),
        "the library file is read, not downloaded"
    );
    let library = runtime.state.library.as_ref().unwrap();
    assert!(library.find("cat", Kind::Webp).is_some());
    assert_eq!(fs::read(&clipboard.calls()[0]).unwrap(), webp_bytes);
}

#[test]
fn a_magick_failure_reports_could_not_create_image_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let source = Rc::new(FakeSource::new(b"source gif".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Fail(CommandError::Failed {
        program: "magick".to_string(),
        status: 1,
        stderr: "no webp delegate".to_string(),
    }));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        Mode::Search,
        library,
        source,
        clipboard.clone(),
        runner,
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::CopyImage);
    execute(&mut runtime);

    let error = CommandError::Failed {
        program: "magick".to_string(),
        status: 1,
        stderr: "no webp delegate".to_string(),
    };
    assert_eq!(
        footer_text(&runtime),
        format!("{}: {error}", app::STATUS_IMAGE_FAILED),
        "the image failure copy appears once, before the reason"
    );
    assert!(!runtime.state.quit_requested);
    assert!(runtime.state.library.as_ref().unwrap().entries().is_empty());
    assert!(clipboard.calls().is_empty());
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != gif_search::library::manifest::MANIFEST_NAME)
        .collect();
    assert!(leftovers.is_empty(), "no temp left: {leftovers:?}");
}

#[test]
fn an_image_clipboard_failure_names_the_tool_and_removes_the_copy_once_file() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let copy_once = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::new(b"source gif".to_vec()));
    let clipboard = Rc::new(FakeClipboard::failing(ClipboardError::Missing {
        tool: "wl-copy".to_string(),
    }));
    let runner = TestRunner::new(ActionKind::Write(fs::read(fixture("still.webp")).unwrap()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        Mode::Search,
        library,
        source,
        clipboard,
        runner,
        copy_once.path().to_path_buf(),
    ));

    press(&mut runtime, Action::CopyImageOnce);
    execute(&mut runtime);

    let error = ClipboardError::Missing {
        tool: "wl-copy".to_string(),
    };
    assert_eq!(
        footer_text(&runtime),
        error.to_string(),
        "a clipboard failure is not an image failure"
    );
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
fn an_already_cached_webp_copies_with_zero_source_calls() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let webp = fs::read(fixture("still.webp")).unwrap();
    library
        .add_bytes(
            "cat",
            "Cat",
            Kind::Webp,
            70,
            50,
            Source::Remote,
            1,
            false,
            &webp,
        )
        .unwrap();
    let source = Rc::new(FakeSource::new(b"unused".to_vec()));
    let clipboard = Rc::new(FakeClipboard::new());
    let runner = TestRunner::new(ActionKind::Write(Vec::new()));
    let mut runtime = runtime(state(
        vec![search_result("cat")],
        Mode::Search,
        library,
        source.clone(),
        clipboard.clone(),
        runner.clone(),
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::CopyImage);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_IMAGE_COPIED);
    assert!(source.downloads.borrow().is_empty());
    assert!(runner.calls().is_empty());
    let path = &clipboard.calls()[0];
    assert!(path.starts_with(runtime.state.library.as_ref().unwrap().dir()));
    assert_eq!(fs::read(path).unwrap(), webp);
}

#[test]
fn copying_a_cached_webp_again_moves_it_to_the_front() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let webp = fs::read(fixture("still.webp")).unwrap();
    for (id, added_at) in [("cat", 1), ("dog", 2)] {
        library
            .add_bytes(
                id,
                id,
                Kind::Webp,
                70,
                50,
                Source::Remote,
                added_at,
                false,
                &webp,
            )
            .unwrap();
    }
    assert_eq!(
        library.entries()[0].id,
        "dog",
        "the setup has cat behind dog"
    );
    let cat = local_item(&library, library.find("cat", Kind::Webp).unwrap());
    let mut runtime = runtime(state(
        vec![cat],
        Mode::Home,
        library,
        Rc::new(FakeSource::new(b"unused".to_vec())),
        Rc::new(FakeClipboard::new()),
        TestRunner::new(ActionKind::Write(Vec::new())),
        dir.path().join("copy-once"),
    ));

    press(&mut runtime, Action::CopyImage);
    execute(&mut runtime);

    assert_eq!(footer_text(&runtime), app::STATUS_IMAGE_COPIED);
    let order: Vec<_> = Library::open(dir.path())
        .unwrap()
        .entries()
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    assert_eq!(order, ["cat", "dog"], "read back from disk");
}
