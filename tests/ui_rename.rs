//! Rename: the modal, renaming one library variant, refusals and the bindings' reach.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gif_search::app::{
    self, AppState, Mode, REFUSED_SECONDS, STATUS_RENAME_LIBRARY_ONLY, StartOptions, view,
};
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::{Kind, Library, RenameError};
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

fn library_dir(dir: &Path) -> PathBuf {
    dir.join("library")
}

/// A library holding `files` (copied from fixtures by extension).
fn with_files(dir: &Path, files: &[&str]) {
    let library = library_dir(dir);
    fs::create_dir_all(&library).unwrap();
    for name in files {
        let source = if name.ends_with(".webp") {
            "still.webp"
        } else {
            "square.gif"
        };
        fs::copy(fixture(source), library.join(name)).unwrap();
    }
}

fn start(dir: &Path) -> AppState {
    let config = dir.join("config.toml");
    fs::write(&config, "api_key = \"test-key\"\n").unwrap();
    let home = dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();
    let source: Rc<dyn GifSource> = Rc::new(FakeSource);
    let library = Library::open(library_dir(dir)).unwrap();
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

fn key(runtime: &mut Runtime<AppState>, key: Key) {
    runtime.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    advance(runtime, 2);
}

fn click(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime
        .find(key)
        .unwrap_or_else(|| panic!("{key} is on screen"));
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(runtime, 2);
}

fn text_of(runtime: &Runtime<AppState>, key: &str) -> Option<String> {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

fn selected(runtime: &Runtime<AppState>) -> GifResult {
    runtime.state.visible_items()[runtime.state.selected].clone()
}

/// The library's `(id, kind, title, file)` rows in recency order, read back from disk.
fn reopened_rows(dir: &Path) -> Vec<(String, Kind, String, String)> {
    Library::open(library_dir(dir))
        .unwrap()
        .entries()
        .iter()
        .map(|entry| {
            (
                entry.id.clone(),
                entry.kind,
                entry.title.clone(),
                entry.file.clone(),
            )
        })
        .collect()
}

/// Opens the modal on the selected item, replaces the name with `name` and presses Enter.
fn rename_to(runtime: &mut Runtime<AppState>, name: &str) {
    press(runtime, Action::Rename);
    key(runtime, Key::Text(name.into()));
    key(runtime, Key::Enter);
}

#[test]
fn the_rename_binding_opens_the_shared_modal_with_the_name_selected() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    let item = selected(&runtime);

    press(&mut runtime, Action::Rename);

    assert!(
        runtime.find("modal-card").is_some(),
        "the shared modal opens"
    );
    assert!(runtime.find("grid").is_some(), "over the home grid");
    assert_eq!(runtime.presented_focus_key(), Some("modal-input"));
    let edit = &runtime
        .state
        .modal
        .as_ref()
        .unwrap()
        .input
        .as_ref()
        .unwrap()
        .edit;
    assert_eq!(edit.text, item.title, "the input holds the current name");
    assert_eq!(
        (edit.anchor, edit.focus),
        (0, item.title.len()),
        "the name is selected"
    );
    let primary = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("modal-primary"))
        .expect("a primary button");
    assert_eq!(primary.label.as_deref(), Some("Save"));
    assert!(runtime.find("modal-secondary").is_none(), "only one button");
}

#[test]
fn enter_renames_only_the_selected_variant_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif", "cat.webp"]);
    let mut runtime = render(start(dir.path()));
    let item = selected(&runtime);
    let kind = item.kind.unwrap();
    let before = reopened_rows(dir.path());

    rename_to(&mut runtime, "Dog");

    assert!(runtime.state.modal.is_none(), "the modal closes");
    let file = format!("Dog.{}", kind.extension());
    let expected: Vec<_> = before
        .into_iter()
        .map(|row| {
            if (row.0.as_str(), row.1) == (item.id.as_str(), kind) {
                ("Dog".to_string(), kind, "Dog".to_string(), file.clone())
            } else {
                row
            }
        })
        .collect();
    assert_eq!(
        reopened_rows(dir.path()),
        expected,
        "only the selected variant is renamed, in place"
    );
    assert!(library_dir(dir.path()).join(&file).exists());
    assert!(!item.file.unwrap().exists(), "the old file is gone");
}

#[test]
fn the_save_button_renames() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));

    press(&mut runtime, Action::Rename);
    key(&mut runtime, Key::Text("Dog".into()));
    click(&mut runtime, "modal-primary");

    assert!(runtime.state.modal.is_none());
    assert_eq!(reopened_rows(dir.path())[0].2, "Dog");
}

#[test]
fn escape_closes_the_modal_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    let before = reopened_rows(dir.path());
    let item = selected(&runtime);

    press(&mut runtime, Action::Rename);
    key(&mut runtime, Key::Text("Dog".into()));
    key(&mut runtime, Key::Escape);

    assert!(runtime.state.modal.is_none(), "Escape closes the modal");
    assert!(runtime.find("modal-card").is_none());
    assert!(
        !runtime.state.quit_requested,
        "Escape does not reach the grid"
    );
    assert_eq!(reopened_rows(dir.path()), before, "nothing is renamed");
    assert_eq!(
        runtime.presented_focus_key(),
        Some(grid::cell_key(&item).as_str())
    );
}

#[test]
fn a_blank_name_keeps_the_modal_open_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    let before = reopened_rows(dir.path());

    rename_to(&mut runtime, "   ");

    assert!(runtime.find("modal-card").is_some(), "the modal stays open");
    assert_eq!(
        text_of(&runtime, "modal-message"),
        Some(RenameError::Blank.to_string())
    );
    assert_eq!(reopened_rows(dir.path()), before);
}

#[test]
fn a_taken_name_keeps_the_modal_open_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif", "dog.gif"]);
    let mut runtime = render(start(dir.path()));
    let before = reopened_rows(dir.path());
    let other = runtime
        .state
        .visible_items()
        .into_iter()
        .find(|item| item.id != selected(&runtime).id)
        .unwrap()
        .title
        .clone();

    rename_to(&mut runtime, &other);

    assert!(runtime.find("modal-card").is_some(), "the modal stays open");
    let message = text_of(&runtime, "modal-message").unwrap();
    assert_eq!(
        message,
        RenameError::Taken(format!("{other}.gif")).to_string()
    );
    assert_eq!(reopened_rows(dir.path()), before, "nothing is overwritten");
}

#[test]
fn an_unchanged_name_just_closes_the_modal() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    let manifest = fs::read(library_dir(dir.path()).join("manifest.json")).unwrap();

    press(&mut runtime, Action::Rename);
    key(&mut runtime, Key::Enter);

    assert!(runtime.state.modal.is_none());
    assert_eq!(
        fs::read(library_dir(dir.path()).join("manifest.json")).unwrap(),
        manifest
    );
}

#[test]
fn a_renamed_item_keeps_its_position_selection_and_the_filter() {
    let dir = tempfile::tempdir().unwrap();
    with_files(
        dir.path(),
        &["cat-a.gif", "cat-b.gif", "cat-c.gif", "dog.gif"],
    );
    let mut runtime = render(start(dir.path()));
    runtime.update(|state, _| state.query = TextEdit::new("cat"));
    advance(&mut runtime, 1);
    runtime.update(|state, _| state.selected = 1);
    advance(&mut runtime, 1);
    let order: Vec<String> = runtime
        .state
        .visible_items()
        .iter()
        .map(|item| item.id.clone())
        .collect();

    rename_to(&mut runtime, "cat renamed");

    assert_eq!(runtime.state.query.text, "cat", "the filter text is kept");
    assert_eq!(runtime.state.selected, 1, "the selection stays on the item");
    let mut expected = order;
    expected[1] = "cat renamed".to_string();
    let shown: Vec<String> = runtime
        .state
        .visible_items()
        .iter()
        .map(|item| item.id.clone())
        .collect();
    assert_eq!(shown, expected, "same position, recency unchanged");
    let item = selected(&runtime);
    assert_eq!(item.title, "cat renamed", "the grid shows the new name");
    assert_eq!(
        runtime.presented_focus_key(),
        Some(grid::cell_key(&item).as_str()),
        "the renamed cell has focus"
    );
}

#[test]
fn rename_on_a_search_result_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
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

    press(&mut runtime, Action::Rename);

    assert!(runtime.state.modal.is_none(), "no modal opens");
    assert_eq!(
        runtime.state.status.as_deref(),
        Some(STATUS_RENAME_LIBRARY_ONLY)
    );
    advance(&mut runtime, (REFUSED_SECONDS * 60.0) as usize - 10);
    assert_eq!(
        runtime.state.status.as_deref(),
        Some(STATUS_RENAME_LIBRARY_ONLY),
        "the refusal stays up until REFUSED_SECONDS"
    );
    advance(&mut runtime, 15);
    assert_eq!(
        text_of(&runtime, "footer-hints"),
        Some(footer::hints(
            &runtime.state.config.keybinds,
            footer::Screen::Search
        )),
        "the refusal times out"
    );
}

#[test]
fn rename_does_nothing_on_the_import_screen() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::Import);
    assert_eq!(runtime.state.mode, Mode::Import);

    press(&mut runtime, Action::Rename);

    assert!(runtime.state.modal.is_none());
    assert!(runtime.find("modal-card").is_none());
    assert_eq!(runtime.state.status, None, "no refusal either");
}

#[test]
fn rename_does_not_fire_while_the_search_field_has_focus() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::FocusSearch);
    assert_eq!(runtime.presented_focus_key(), Some("search"));

    press(&mut runtime, Action::Rename);

    assert!(runtime.state.modal.is_none());
    assert!(runtime.find("modal-card").is_none());
}

#[test]
fn delete_does_not_fire_while_the_search_field_has_focus() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::FocusSearch);
    assert_eq!(runtime.presented_focus_key(), Some("search"));

    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Delete);

    assert!(runtime.state.delete_armed.is_none(), "delete does not arm");
    assert_eq!(runtime.state.status, None);
    assert!(library_dir(dir.path()).join("cat.gif").exists());
    assert_eq!(runtime.state.library.as_ref().unwrap().entries().len(), 1);
}

#[test]
fn import_does_not_fire_while_the_search_field_has_focus() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::FocusSearch);
    assert_eq!(runtime.presented_focus_key(), Some("search"));

    press(&mut runtime, Action::Import);

    assert_eq!(runtime.state.mode, Mode::Home);
}

#[test]
fn a_custom_rename_binding_opens_the_modal() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif"]);
    let mut state = start(dir.path());
    state
        .config
        .keybinds
        .set(Action::Rename, vec![Combo::parse("alt+n").unwrap()]);
    let mut runtime = render(state);

    press(&mut runtime, Action::Rename);

    assert!(runtime.find("modal-card").is_some());
}

#[test]
fn grid_bindings_do_nothing_while_the_rename_modal_is_open() {
    let dir = tempfile::tempdir().unwrap();
    with_files(dir.path(), &["cat.gif", "dog.gif"]);
    let mut runtime = render(start(dir.path()));
    let selection = runtime.state.selected;

    press(&mut runtime, Action::Rename);
    press(&mut runtime, Action::Delete);
    press(&mut runtime, Action::Import);

    assert!(runtime.state.delete_armed.is_none(), "delete does not arm");
    assert_eq!(runtime.state.mode, Mode::Home, "import does not open");
    assert_eq!(runtime.state.selected, selection);
    assert!(runtime.find("modal-card").is_some(), "the modal stays open");
}
