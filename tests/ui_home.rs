//! Library-backed home screen: filtering, restoring and handing off to search.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use common::{QuerySource, cell_keys, fixture, press};
use gif_search::app::{self, AppState, view};
use gif_search::config::DEFAULT_GRID_MIN_SIDE;
use gif_search::keybinds::Action;
use gif_search::library::{Kind, Library, Source};
use gif_search::ui::{grid, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};

fn start(dir: &Path) -> (AppState, Rc<QuerySource>) {
    let fake = Rc::new(QuerySource::default());
    let library = Library::open(dir.join("library")).unwrap();
    (common::start(dir, library, fake.clone(), None), fake)
}

fn render(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

fn type_text(runtime: &mut Runtime<AppState>, text: &str) {
    runtime.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);
}

fn scroll_to(runtime: &mut Runtime<AppState>, offset: f32) {
    runtime.update(|_, tx: &mut Tx| tx.scroll_to_instant("grid", 0.0, offset));
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }
}

#[test]
fn the_home_screen_renders_library_entries_most_recent_first() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("newer.gif")).unwrap();
    fs::copy(fixture("still.webp"), library_dir.join("older.webp")).unwrap();

    let (state, _fake) = start(dir.path());
    let runtime = render(state);

    assert_eq!(cell_keys(&runtime).len(), 2);
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.key.as_deref() == Some("cell-newer-gif"))
    );
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.key.as_deref() == Some("cell-older-webp"))
    );
}

#[test]
fn a_library_cell_shows_the_size_of_its_file_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    let path = library_dir.join("big.gif");
    fs::copy(fixture("large.gif"), &path).unwrap();

    let (state, _fake) = start(dir.path());
    let runtime = render(state);

    let size = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("size-cell-big-gif"))
        .and_then(|element| element.text);
    assert_eq!(
        size,
        Some(grid::file_size(fs::metadata(&path).unwrap().len()))
    );
}

#[test]
fn a_gif_that_could_not_be_compressed_shows_its_size_in_accent() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    for (id, compression_failed) in [("failed", true), ("fine", false)] {
        library
            .add_bytes(
                id,
                id,
                Kind::Gif,
                1,
                1,
                Source::Remote,
                1,
                compression_failed,
                b"gif",
            )
            .unwrap();
    }

    let (state, _fake) = start(dir.path());
    let colors = state.config.colors;
    assert_ne!(colors.accent, colors.muted, "the two roles must differ");
    let runtime = render(state);

    let size_colour = |key: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} exists"))
            .text_color
    };
    assert_eq!(size_colour("size-cell-failed-gif"), Some(colors.accent));
    assert_eq!(size_colour("size-cell-fine-gif"), Some(colors.muted));
}

#[test]
fn launch_focuses_the_grid_and_typing_never_enters_text() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("a.gif")).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("b.gif")).unwrap();
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);

    let focused = runtime.presented_focus_key();
    assert_ne!(
        focused.as_deref(),
        Some("search"),
        "the search box is not focused at launch"
    );
    assert!(
        focused
            .as_deref()
            .is_some_and(|key| key.starts_with("cell-")),
        "the grid selection has focus at launch, got {focused:?}"
    );
    type_text(&mut runtime, "j");
    assert!(
        runtime.state.query.text.is_empty(),
        "typing on the grid does not enter text"
    );
    assert_eq!(
        runtime.state.selected, 1,
        "the configured down binding moved the selection"
    );
}

#[test]
fn launch_does_not_leave_the_search_box_focused() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("a.gif")).unwrap();
    let (mut state, _fake) = start(dir.path());
    // The first commit can hand the field focus before `poll` asks for the grid; the field's
    // model then keeps winning unless launch clears it.
    state.query.focused = true;
    let runtime = render(state);

    assert_ne!(
        runtime.presented_focus_key().as_deref(),
        Some("search"),
        "the search box is not focused at launch, whatever the first commit did"
    );
    assert!(
        !runtime.state.query.focused,
        "the field model no longer claims focus"
    );
}

#[test]
fn an_empty_library_launches_with_the_grid_focused() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);

    let focused = runtime.presented_focus_key();
    assert_ne!(
        focused.as_deref(),
        Some("search"),
        "the search box is not focused"
    );
    assert_eq!(focused.as_deref(), Some("grid"), "the empty grid has focus");
    press(&mut runtime, Action::Quit, 2);
    assert!(
        runtime.state.quit_requested,
        "Escape on the empty grid quits"
    );
}

#[test]
fn focus_search_selects_the_query_and_escape_returns_to_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("a.gif")).unwrap();
    let (mut state, _fake) = start(dir.path());
    state.query = rune::TextEdit::new("a");
    let mut runtime = render(state);

    press(&mut runtime, Action::FocusSearch, 2);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("search"),
        "the binding focuses the search box"
    );
    assert_eq!(
        (runtime.state.query.anchor, runtime.state.query.focus),
        (0, runtime.state.query.text.len()),
        "the binding selects the whole query"
    );

    type_text(&mut runtime, "b");
    assert_eq!(
        runtime.state.query.text, "b",
        "typing replaces the selection"
    );
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }

    assert_ne!(
        runtime.presented_focus_key().as_deref(),
        Some("search"),
        "Escape leaves the search box"
    );
    assert_eq!(runtime.state.query.text, "b", "Escape keeps the typed text");
    assert!(
        !runtime.state.quit_requested,
        "Escape in the field does not quit"
    );
}

#[test]
fn typing_filters_the_library_and_clearing_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("Happy Cat.gif")).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("Dog.gif")).unwrap();
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);
    press(&mut runtime, Action::FocusSearch, 2);

    type_text(&mut runtime, "cat");

    let keys = cell_keys(&runtime);
    assert!(keys.contains(&"cell-Happy Cat-gif".to_string()), "{keys:?}");
    assert!(!keys.contains(&"cell-Dog-gif".to_string()), "{keys:?}");

    runtime.update(|state, _| state.query = rune::TextEdit::new(""));
    runtime.frame(1.0 / 60.0);
    runtime.frame(1.0 / 60.0);
    assert!(cell_keys(&runtime).contains(&"cell-Dog-gif".to_string()));
}

#[test]
fn typing_pauses_fire_a_search_without_enter() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = start(dir.path());
    let mut runtime = render(state);
    press(&mut runtime, Action::FocusSearch, 2);

    type_text(&mut runtime, "cats");
    for _ in 0..90 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(*fake.calls.borrow(), ["cats".to_string()]);
}

#[test]
fn enter_in_the_home_search_box_defocuses_without_searching() {
    let dir = tempfile::tempdir().unwrap();
    let (state, fake) = start(dir.path());
    let mut runtime = render(state);
    press(&mut runtime, Action::FocusSearch, 2);

    type_text(&mut runtime, "cat");
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);
    assert!(
        fake.calls.borrow().is_empty(),
        "Enter never searches, it only leaves the box"
    );
    assert_ne!(
        runtime.presented_focus_key().as_deref(),
        Some("search"),
        "Enter defocuses to the grid"
    );

    // The pending search still fires on its timer.
    for _ in 0..90 {
        runtime.frame(1.0 / 60.0);
    }
    assert_eq!(*fake.calls.borrow(), ["cat".to_string()]);
}

/// A library directory with `count` distinct GIFs plus `extra` names, all copies of the fixture.
fn library_of(dir: &Path, count: usize, extra: &[&str]) -> PathBuf {
    let library = dir.join("library");
    fs::create_dir_all(&library).unwrap();
    for index in 0..count {
        fs::copy(
            fixture("square.gif"),
            library.join(format!("g{index:03}.gif")),
        )
        .unwrap();
    }
    for name in extra {
        fs::copy(fixture("square.gif"), library.join(name)).unwrap();
    }
    library
}

#[test]
fn a_filter_that_shrinks_the_list_clamps_the_scroll_offset() {
    let dir = tempfile::tempdir().unwrap();
    library_of(dir.path(), 200, &["solo.gif"]);
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);
    scroll_to(
        &mut runtime,
        20.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
    );
    assert!(runtime.state.scroll_y > 0.0, "the library scrolled");

    press(&mut runtime, Action::FocusSearch, 2);
    type_text(&mut runtime, "solo");
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(
        runtime.state.visible_items().len(),
        1,
        "only the matching item stays"
    );
    assert_eq!(
        runtime.state.scroll_y, 0.0,
        "the offset clamps to the last valid row of the shorter list"
    );
}

#[test]
fn escape_from_the_search_field_keeps_the_scroll_offset() {
    let dir = tempfile::tempdir().unwrap();
    library_of(dir.path(), 200, &[]);
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);
    scroll_to(
        &mut runtime,
        20.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
    );
    let scrolled = runtime.state.scroll_y;
    assert!(scrolled > 0.0);

    press(&mut runtime, Action::FocusSearch, 2);
    assert_eq!(
        runtime.state.scroll_y, scrolled,
        "focusing the search box does not scroll the grid"
    );

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(
        runtime.state.scroll_y, scrolled,
        "returning focus to the grid keeps the offset"
    );
}

#[test]
fn deleting_a_library_item_keeps_the_scroll_offset() {
    let dir = tempfile::tempdir().unwrap();
    library_of(dir.path(), 200, &[]);
    let (state, _fake) = start(dir.path());
    let mut runtime = render(state);
    runtime.update(|state, _| state.selected = 40);
    scroll_to(
        &mut runtime,
        10.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
    );
    let scrolled = runtime.state.scroll_y;
    assert!(scrolled > 0.0);

    press(&mut runtime, Action::Delete, 2);
    press(&mut runtime, Action::Delete, 2);

    assert_eq!(runtime.state.items.len(), 199, "one item was deleted");
    assert!(
        (runtime.state.scroll_y - scrolled).abs() < 1.0,
        "the offset is kept across the rebuild: {} vs {scrolled}",
        runtime.state.scroll_y
    );
}
