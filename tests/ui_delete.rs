//! Delete: arm, confirm, cancel, refusal on search results, per-variant removal.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gif_search::app::{
    self, AppState, DELETE_ARM_SECONDS, Mode, REFUSED_SECONDS, STATUS_DELETE_ARMED,
    STATUS_DELETE_CACHED_ONLY, STATUS_DELETE_FAILED, StartOptions, view,
};
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::{Kind, Library, MANIFEST_NAME};
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use gif_search::ui::{footer, grid};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit};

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

fn library_files(runtime: &Runtime<AppState>) -> Vec<String> {
    let library = runtime.state.library.as_ref().unwrap();
    let mut names: Vec<String> = fs::read_dir(library.dir())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != MANIFEST_NAME)
        .collect();
    names.sort();
    names
}

fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .unwrap_or_default()
}

fn selected_ring(runtime: &Runtime<AppState>) -> String {
    grid::ring_key(runtime.state.visible_items()[runtime.state.selected])
}

fn border(runtime: &Runtime<AppState>, key: &str) -> Option<rune::Color> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.border_color)
}

/// A library with the GIF and WebP variants of one id.
fn variants(dir: &Path) -> PathBuf {
    let library = dir.join("library");
    fs::create_dir_all(&library).unwrap();
    fs::copy(fixture("square.gif"), library.join("cat.gif")).unwrap();
    fs::copy(fixture("still.webp"), library.join("cat.webp")).unwrap();
    library
}

#[test]
fn the_first_delete_press_arms_and_paints_the_danger_border() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let entries = runtime.state.library.as_ref().unwrap().entries().len();
    let files = library_files(&runtime);
    let item = runtime.state.visible_items()[runtime.state.selected].clone();

    // Move the clock off zero so a wrong `now * DELETE_ARM_SECONDS` is distinguishable.
    runtime.frame(1.0);
    press(&mut runtime, Action::Delete);

    let armed = runtime.state.delete_armed.as_ref().expect("armed");
    assert_eq!(armed.id, item.id);
    assert_eq!(Some(armed.kind), item.kind);
    let remaining = armed.until - runtime.clock;
    assert!(
        (remaining - DELETE_ARM_SECONDS).abs() < 0.2,
        "the arm lasts DELETE_ARM_SECONDS: {remaining}"
    );
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries().len(),
        entries,
        "the first press changes nothing"
    );
    assert_eq!(library_files(&runtime), files, "no file is removed yet");
    advance(&mut runtime, 20);
    let danger = runtime.state.config.colors.danger;
    let painted = border(&runtime, &selected_ring(&runtime)).expect("a bordered cell");
    assert!(
        (painted.r - danger.r).abs() < 0.01
            && (painted.g - danger.g).abs() < 0.01
            && (painted.b - danger.b).abs() < 0.01,
        "the armed cell paints the danger border: {painted:?} vs {danger:?}"
    );

    let binding = runtime.state.config.keybinds.get(Action::Delete)[0].render();
    let footer = footer_text(&runtime);
    assert!(
        footer.contains(&binding) && footer.contains(STATUS_DELETE_ARMED),
        "the armed hint names the configured binding: {footer:?}"
    );
}

#[test]
fn the_second_press_removes_only_the_armed_variant() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let removed = runtime.state.visible_items()[runtime.state.selected].clone();
    let kept_kind = match removed.kind {
        Some(Kind::Gif) => Kind::Webp,
        Some(Kind::Webp) => Kind::Gif,
        None => panic!("library item without a kind"),
    };

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);

    let library = runtime.state.library.as_ref().unwrap();
    assert_eq!(library.entries().len(), 1, "one variant is left");
    assert_eq!(library.entries()[0].kind, kept_kind);
    assert!(
        library.find(&removed.id, removed.kind.unwrap()).is_none(),
        "the armed variant's manifest entry is gone"
    );
    assert!(
        !library
            .dir()
            .join(removed.file.as_ref().unwrap().file_name().unwrap())
            .exists(),
        "the armed variant's file is gone"
    );
    assert_eq!(runtime.state.mode, Mode::Home, "the app stays on home");
    assert_eq!(runtime.state.selected, 0, "the selection is clamped");
    assert!(runtime.state.delete_armed.is_none());
}

#[test]
fn a_movement_key_cancels_the_arm() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let entries = runtime.state.library.as_ref().unwrap().entries().len();

    press(&mut runtime, Action::Delete);
    assert!(runtime.state.delete_armed.is_some());
    press(&mut runtime, Action::MoveRight);

    assert!(runtime.state.delete_armed.is_none(), "movement cancels");
    assert_eq!(
        footer_text(&runtime),
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Home),
        "hints replace the armed message"
    );
    assert_ne!(
        border(&runtime, &selected_ring(&runtime)),
        Some(runtime.state.config.colors.danger),
        "the danger border reverts"
    );

    press(&mut runtime, Action::Delete);
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries().len(),
        entries,
        "the next press only arms again"
    );
}

#[test]
fn waiting_past_the_timeout_cancels_the_arm() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let entries = runtime.state.library.as_ref().unwrap().entries().len();

    press(&mut runtime, Action::Delete);
    assert!(runtime.state.delete_armed.is_some());

    let frames = (DELETE_ARM_SECONDS * 60.0) as usize + 5;
    advance(&mut runtime, frames);

    assert!(runtime.state.delete_armed.is_none(), "the timeout cancels");
    assert_eq!(runtime.state.status, None);
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries().len(),
        entries,
        "nothing is deleted"
    );
}

#[test]
fn delete_on_a_search_result_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let entries = start(dir.path()).library.unwrap().entries().len();
    let mut state = start(dir.path());
    state.mode = Mode::Search;
    state.query = TextEdit::new("cats");
    state.search_query = "cats".to_string();
    state.items = vec![GifResult {
        id: "remote".to_string(),
        title: "Remote".to_string(),
        ..GifResult::default()
    }];
    let mut runtime = render(state);

    press(&mut runtime, Action::Delete);

    assert_eq!(
        runtime.state.status.as_deref(),
        Some(STATUS_DELETE_CACHED_ONLY)
    );
    assert!(runtime.state.delete_armed.is_none());
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries().len(),
        entries,
        "nothing is touched"
    );

    let frames = (REFUSED_SECONDS * 60.0) as usize + 5;
    advance(&mut runtime, frames);
    assert_eq!(
        footer_text(&runtime),
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Search),
        "the refusal times out"
    );
    assert_eq!(
        runtime.state.library.as_ref().unwrap().entries().len(),
        entries
    );
}

#[test]
fn deleting_keeps_the_same_index_when_clamped() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    for name in ["a.gif", "b.gif", "c.gif"] {
        fs::copy(fixture("square.gif"), library_dir.join(name)).unwrap();
    }
    let mut runtime = render(start(dir.path()));
    runtime.update(|state, _| state.selected = 1);
    advance(&mut runtime, 1);
    let next_id = runtime.state.items[2].id.clone();

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);

    assert_eq!(runtime.state.selected, 1, "the index is kept");
    assert_eq!(
        runtime.state.items[1].id, next_id,
        "the item after the deleted one moves into the index"
    );

    // Deleting the last item clamps to the new last index.
    runtime.update(|state, _| state.selected = state.items.len() - 1);
    advance(&mut runtime, 1);
    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);
    assert_eq!(runtime.state.selected, 0);
    assert_eq!(runtime.state.items.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_failed_delete_keeps_the_item_and_reports_the_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let library_dir = variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let item = runtime.state.visible_items()[runtime.state.selected].clone();
    let files_before = library_files(&runtime);
    let manifest_before = fs::read(library_dir.join(MANIFEST_NAME)).unwrap();

    // A write-protected library directory makes removing the media file fail.
    let mut perms = fs::metadata(&library_dir).unwrap().permissions();
    perms.set_mode(0o555);
    fs::set_permissions(&library_dir, perms).unwrap();

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);
    // A failure uses the normal status time (seconds), not the frame clock scaled by it.
    for _ in 0..60 {
        runtime.frame(1.0 / 60.0);
    }

    let status = runtime.state.status.clone();
    let still_listed = runtime
        .state
        .visible_items()
        .iter()
        .any(|visible| visible.id == item.id && visible.kind == item.kind);
    let still_in_library = runtime
        .state
        .library
        .as_ref()
        .unwrap()
        .find(&item.id, item.kind.expect("library item kind"))
        .is_some();
    let files_after = library_files(&runtime);
    let manifest_after = fs::read(library_dir.join(MANIFEST_NAME)).unwrap();

    let mut perms = fs::metadata(&library_dir).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&library_dir, perms).unwrap();

    let status = status.expect("a failed delete is reported in the footer");
    assert!(
        status.starts_with(STATUS_DELETE_FAILED),
        "the message names the failure: {status:?}"
    );
    assert!(
        status.contains(&item.id),
        "the message names the item's file: {status:?}"
    );
    assert!(still_listed, "the item stays in the grid");
    assert!(still_in_library, "the library still holds the entry");
    assert!(
        runtime.state.delete_armed.is_none(),
        "the next press arms again instead of retrying"
    );
    assert_eq!(files_after, files_before, "no media file was removed");
    assert_eq!(manifest_after, manifest_before, "the manifest is unchanged");
}

#[test]
fn deleting_an_item_whose_file_vanished_removes_it_without_an_error() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let item = runtime.state.visible_items()[runtime.state.selected].clone();
    let kind = item.kind.expect("library item kind");
    let entry = runtime
        .state
        .library
        .as_ref()
        .unwrap()
        .find(&item.id, kind)
        .unwrap()
        .clone();
    let path = runtime.state.library.as_ref().unwrap().path_for(&entry);
    fs::remove_file(&path).unwrap();

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);

    assert!(
        runtime
            .state
            .library
            .as_ref()
            .unwrap()
            .find(&item.id, kind)
            .is_none(),
        "the entry is removed even though its file was already gone"
    );
    assert_eq!(
        runtime.state.status, None,
        "a missing file counts as deleted, not an error"
    );
    assert_eq!(runtime.state.visible_items().len(), 1, "the grid refreshed");
}

#[test]
fn the_armed_hint_uses_a_custom_delete_binding() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    let custom = Combo::parse("x").unwrap();
    runtime.update(|state, _| {
        state
            .config
            .keybinds
            .set(Action::Delete, vec![custom.clone()]);
    });
    advance(&mut runtime, 1);

    press(&mut runtime, Action::Delete);

    assert!(runtime.state.delete_armed.is_some());
    let footer = footer_text(&runtime);
    assert!(
        footer.contains(&custom.render()),
        "the configured binding is in the hint: {footer:?}"
    );
    assert!(!footer.contains("Ctrl"), "no hard-coded default key");
}

/// Runs frames until the runtime clock reaches `t`.
fn advance_to(runtime: &mut Runtime<AppState>, t: f64) {
    while runtime.clock < t {
        runtime.frame((t - runtime.clock).min(1.0 / 60.0));
    }
}

/// Presses `action` and returns the window `[earliest, latest]` its handler's clock lies in.
fn press_timed(runtime: &mut Runtime<AppState>, action: Action) -> (f64, f64) {
    let before = runtime.clock;
    press(runtime, action);
    (before, runtime.clock)
}

#[test]
fn the_armed_hint_lasts_two_seconds() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));

    let (earliest, latest) = press_timed(&mut runtime, Action::Delete);

    advance_to(&mut runtime, earliest + 2.0 - 0.1);
    assert!(runtime.state.delete_armed.is_some(), "still armed");
    assert!(footer_text(&runtime).contains(STATUS_DELETE_ARMED));
    advance_to(&mut runtime, latest + 2.0 + 0.1);
    assert!(runtime.state.delete_armed.is_none(), "expired");
    assert_eq!(
        footer_text(&runtime),
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Home)
    );
}

#[test]
fn the_cached_only_refusal_lasts_one_and_a_half_seconds() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut state = start(dir.path());
    state.mode = Mode::Search;
    state.query = TextEdit::new("cats");
    state.search_query = "cats".to_string();
    state.items = vec![GifResult {
        id: "remote".to_string(),
        title: "Remote".to_string(),
        ..GifResult::default()
    }];
    let mut runtime = render(state);

    let (earliest, latest) = press_timed(&mut runtime, Action::Delete);

    advance_to(&mut runtime, earliest + 1.5 - 0.1);
    assert_eq!(footer_text(&runtime), STATUS_DELETE_CACHED_ONLY);
    advance_to(&mut runtime, latest + 1.5 + 0.1);
    assert_eq!(
        footer_text(&runtime),
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Search)
    );
}

#[test]
fn deleting_after_a_search_and_back_stays_on_home() {
    let dir = tempfile::tempdir().unwrap();
    variants(dir.path());
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::FocusSearch);
    runtime.key(KeyEvent {
        key: Key::Text("dogs".into()),
        mods: Mods::default(),
    });
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    advance(&mut runtime, 3);
    assert_eq!(runtime.state.mode, Mode::Search, "the search ran");
    for _ in 0..3 {
        if runtime.state.mode == Mode::Home {
            break;
        }
        press(&mut runtime, Action::Quit);
    }
    assert_eq!(runtime.state.mode, Mode::Home, "back on home");
    let removed = runtime.state.visible_items()[runtime.state.selected].clone();

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);
    advance(&mut runtime, 10);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(runtime.find("search").is_some() && runtime.find("grid").is_some());
    assert!(runtime.find(&grid::cell_key(&removed)).is_none(), "deleted");
    assert_eq!(
        runtime.state.items.len(),
        runtime.state.library.as_ref().unwrap().entries().len(),
        "the grid shows the library"
    );
    assert_eq!(
        footer_text(&runtime),
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Home)
    );
}
