//! Import screen: replaces the grid, collects files from drops, previews lazily, and cancels
//! without importing.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gif_search::app::{self, AppState, Mode, StartOptions, view};
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifSource, KlipyError, Page};
use gif_search::library::Library;
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use gif_search::ui::{grid, import, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const SCALE: f32 = 2.0;

#[derive(Default)]
struct FakeSource;

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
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

fn start(dir: &Path) -> AppState {
    let config = dir.join("config.toml");
    fs::write(&config, "api_key = \"test-key\"\n").unwrap();
    let home = dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();
    let source: Rc<dyn GifSource> = Rc::new(FakeSource);
    let library = Library::open(dir.join("library")).unwrap();

    app::start(StartOptions {
        config_path: &config,
        env: &env,
        requirements: &requirements,
        command: gif_search::cli::Command::Home,
        source: Some(source),
        library: Some(library),
        clipboard: None,
        runner: None,
        copy_once_dir: None,
        clock: None,
    })
}

fn render(mut state: AppState) -> Runtime<AppState> {
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, SCALE));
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
    advance(runtime, 2);
}

fn open_import(runtime: &mut Runtime<AppState>) {
    press(runtime, Action::Import);
    assert_eq!(runtime.state.mode, Mode::Import);
}

fn drop_paths(runtime: &mut Runtime<AppState>, paths: Vec<PathBuf>) {
    let at = runtime.find("import-drop").expect("drop zone");
    runtime.drop_files(paths, Some(at));
    advance(runtime, 3);
}

fn copy_fixture(dir: &Path, from: &str, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::copy(fixture(from), &path).unwrap();
    path
}

fn preview_window(state: &AppState) -> Vec<usize> {
    let files = state.import_files.len();
    media::window(
        state.import_viewport_h,
        state.import_scroll_y,
        files,
        import::PREVIEW_HEIGHT,
    )
    .collect()
}

#[test]
fn opening_import_replaces_the_grid_and_keeps_the_footer() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    assert!(runtime.find("grid").is_some(), "home starts with the grid");

    open_import(&mut runtime);

    assert!(
        runtime.find("grid").is_none(),
        "the import screen replaces the grid"
    );
    assert!(runtime.find("import-drop").is_some(), "the drop zone shows");
    assert!(
        runtime.find("import-choose").is_none(),
        "import is drag-and-drop only: there is no file picker button"
    );
    assert!(
        runtime.find("import-start").is_some(),
        "the Import button shows"
    );
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.key.as_deref() == Some("footer-hints")),
        "the footer stays"
    );
}

#[test]
fn the_import_footer_shows_only_quit() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    let hints = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .expect("footer hints");
    let keybinds = &runtime.state.config.keybinds;

    assert_eq!(
        hints.matches('[').count(),
        1,
        "the import footer lists one binding: {hints:?}"
    );
    let quit = keybinds.get(Action::Quit)[0].render();
    assert!(hints.contains(&format!("[{quit}]")), "{hints:?}");
    for action in [Action::Copy, Action::Delete, Action::MoveLeft] {
        let combo = keybinds.get(action)[0].render();
        assert!(
            !hints.contains(&format!("[{combo}]")),
            "{} is hidden while importing: {hints:?}",
            action.name()
        );
    }
}

#[test]
fn a_drop_adds_previews_and_an_unsupported_file_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let gif = copy_fixture(&files, "square.gif", "square.gif");
    let text = files.join("notes.txt");
    fs::write(&text, "not media").unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    drop_paths(&mut runtime, vec![gif.clone(), text]);

    assert_eq!(runtime.state.import_files, [gif]);
    assert!(runtime.find("preview-0").is_some(), "the preview row shows");
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("square.gif")),
        "the preview names the file"
    );
}

#[test]
fn unsupported_files_are_rejected_even_outside_the_drop_filter() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    fs::write(&text, "not media").unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    runtime.update(|state, _| state.add_import_files(&[text]));
    advance(&mut runtime, 2);

    assert!(
        runtime.state.import_files.is_empty(),
        "the queue itself rejects unsupported files"
    );
    assert!(runtime.find("preview-0").is_none());
}

#[test]
fn the_compress_box_starts_checked_and_toggles() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    assert!(runtime.state.import_compress, "compress starts checked");

    let (x, y) = runtime.find("import-compress").expect("checkbox");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(&mut runtime, 2);
    assert!(!runtime.state.import_compress, "a click unchecks it");

    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(&mut runtime, 2);
    assert!(runtime.state.import_compress, "a second click checks it");
}

#[test]
fn previews_resolve_for_gif_webp_and_png() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let paths = [
        copy_fixture(&files, "square.gif", "one.gif"),
        copy_fixture(&files, "still.webp", "two.webp"),
        copy_fixture(&files, "pixel.png", "three.png"),
    ];
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths.to_vec());

    {
        let media = runtime.state.media.as_ref().expect("media");
        let handles: Vec<_> = paths
            .iter()
            .map(|path| media.preview_image(path, SCALE))
            .collect();
        for image in &handles {
            image.wait().expect("fixture decodes");
        }
        runtime.update(|_, tx| tx.instant());
        advance(&mut runtime, 2);
    }

    for index in 0..paths.len() {
        assert!(
            runtime.find(&format!("preview-{index}-image")).is_some(),
            "preview {index} paints its fixture"
        );
    }
}

#[test]
fn a_200_file_drop_decodes_only_the_visible_previews() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let mut paths = Vec::new();
    for index in 0..200 {
        paths.push(copy_fixture(
            &files,
            "square.gif",
            &format!("p{index:03}.gif"),
        ));
    }
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    let before = runtime.state.media.as_ref().unwrap().requested().len();

    drop_paths(&mut runtime, paths);

    let window = preview_window(&runtime.state);
    assert!(window.len() < 200, "the preview window is bounded");
    assert!(
        runtime.state.import_viewport_h > 0.0,
        "the list is laid out"
    );
    let requested = runtime.state.media.as_ref().unwrap().requested();
    assert_eq!(
        requested.len() - before,
        window.len(),
        "only the visible previews decode"
    );
    let off_screen = runtime.state.import_files[199].display().to_string();
    assert!(
        !requested.contains(&format!("file:{off_screen}")),
        "an off-screen preview never decodes"
    );
}

#[test]
fn scrolling_the_previews_admits_the_next_row() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let mut paths = Vec::new();
    for index in 0..40 {
        paths.push(copy_fixture(
            &files,
            "square.gif",
            &format!("p{index:03}.gif"),
        ));
    }
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);
    let before = preview_window(&runtime.state);
    assert!(
        runtime
            .find(&format!("preview-{}-image", before[0]))
            .is_some(),
        "the first preview paints"
    );

    runtime.update(|_, tx: &mut rune::Tx| {
        tx.scroll_to_instant("import-list", 0.0, import::PREVIEW_HEIGHT);
    });
    advance(&mut runtime, 4);

    let after = preview_window(&runtime.state);
    assert!(runtime.state.import_scroll_y > 0.0, "the scroll is tracked");
    assert_eq!(after[0], before[0] + 1, "one row scrolled");
    assert!(
        !after.contains(&before[0]),
        "the first preview left the window"
    );
    assert!(
        runtime
            .find(&format!("preview-{}-image", before[0]))
            .is_none(),
        "the first preview no longer paints"
    );
    assert!(
        runtime
            .find(&format!("preview-{}-image", after[0]))
            .is_some(),
        "the next preview paints"
    );
}

#[test]
fn escape_returns_to_the_previous_view_without_importing() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("home.gif")).unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    drop_paths(
        &mut runtime,
        vec![copy_fixture(&files, "square.gif", "new.gif")],
    );

    press(&mut runtime, Action::Quit);

    assert_eq!(runtime.state.mode, Mode::Home, "Escape goes back home");
    assert!(
        !runtime.state.quit_requested,
        "Escape in import does not quit"
    );
    let library = runtime.state.library.as_ref().unwrap();
    assert_eq!(library.entries().len(), 1, "the library is untouched");
    assert_eq!(
        library.entries()[0].file,
        "home.gif",
        "no imported entry was written"
    );
    assert_eq!(
        fs::read_dir(library.dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .count(),
        2,
        "only the original media file and manifest exist"
    );
}

#[test]
fn escape_from_an_import_opened_in_search_returns_to_search() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    runtime.update(|state, _| {
        state.mode = Mode::Search;
        state.query = rune::TextEdit::new("cats");
        state.search_query = "cats".to_string();
    });
    advance(&mut runtime, 2);
    open_import(&mut runtime);

    press(&mut runtime, Action::Quit);

    assert_eq!(runtime.state.mode, Mode::Search, "the search view returns");
}

#[test]
fn a_long_file_list_stays_inside_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let mut paths = Vec::new();
    for index in 0..50 {
        paths.push(copy_fixture(
            &files,
            "square.gif",
            &format!("p{index:03}.gif"),
        ));
    }
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);

    let list = runtime.presented("import-list").expect("preview list").0;
    let footer = runtime.presented("footer").expect("footer").0;
    assert!(
        list[1] + list[3] <= footer[1] + 0.5,
        "the list ends above the footer: {list:?} vs {footer:?}"
    );
    assert!(
        list[3] < 50.0 * import::PREVIEW_HEIGHT,
        "the list is bounded, not as tall as its rows: {}",
        list[3]
    );
    assert!(
        runtime.find("preview-49").is_some(),
        "all rows are built and scrollable"
    );
}

#[test]
fn movement_keys_do_not_move_the_hidden_grid_while_importing() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("a.gif")).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("b.gif")).unwrap();
    let mut runtime = render(start(dir.path()));
    let selected = runtime.state.selected;
    open_import(&mut runtime);
    let key = runtime.state.config.keybinds.get(Action::MoveRight)[0].clone();
    runtime.key(key_event(&key));
    advance(&mut runtime, 2);

    assert_eq!(
        runtime.state.selected, selected,
        "the grid selection is frozen"
    );
    assert!(runtime.state.query.text.is_empty());
}

#[test]
fn a_preview_is_decoded_at_the_size_it_is_drawn() {
    // `large.gif` is 600×600, larger than both the preview and the grid cell at this scale.
    let source_side = 600;
    let preview_px = (import::PREVIEW_IMAGE * SCALE).ceil() as u32;
    let cell_px = (grid::IMAGE_POINT_SIZE * SCALE).ceil() as u32;
    assert!(source_side > cell_px && cell_px > preview_px);
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    fs::create_dir_all(&files).unwrap();
    let path = copy_fixture(&files, "large.gif", "big.gif");
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, vec![path.clone()]);

    let media = runtime.state.media.as_ref().expect("media");
    let decodes = media.decodes();
    let preview = media.preview_image(&path, SCALE);
    assert_eq!(
        media.decodes(),
        decodes,
        "the test shares the view's decode"
    );
    let [w, h] = preview.wait().unwrap();
    assert_eq!(
        w.max(h),
        preview_px,
        "the preview decodes at its drawn size"
    );

    let [w, h] = media.local_image(&path, SCALE).wait().unwrap();
    assert_eq!(
        w.max(h),
        cell_px,
        "a grid decode of the same file keeps cell size"
    );
}
