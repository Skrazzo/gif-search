//! Search submission, focus handoff, failures and pagination. Fake source only.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::config::DEFAULT_PER_PAGE;
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::{Kind, Library, Source};
use gif_search::ui::{grid, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit, Tx};

struct FakeSource {
    calls: RefCell<Vec<(String, u32, u32)>>,
    downloads: RefCell<Vec<String>>,
    responses: RefCell<VecDeque<Result<Page, KlipyError>>>,
}

impl FakeSource {
    fn new(responses: Vec<Result<Page, KlipyError>>) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            downloads: RefCell::new(Vec::new()),
            responses: RefCell::new(responses.into()),
        }
    }

    fn calls(&self) -> Vec<(String, u32, u32)> {
        self.calls.borrow().clone()
    }
}

impl GifSource for FakeSource {
    fn search(&self, query: &str, page: u32, per_page: u32) -> Result<Page, KlipyError> {
        self.calls
            .borrow_mut()
            .push((query.to_string(), page, per_page));
        self.responses
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(Page::default()))
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.downloads.borrow_mut().push(url.to_string());
        Ok(vec![1, 2, 3])
    }
}

fn item(id: &str) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: id.to_string(),
        ..GifResult::default()
    }
}

fn page(ids: &[&str], has_next: bool) -> Page {
    Page {
        items: ids.iter().map(|id| item(id)).collect(),
        has_next,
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

fn runtime_with(source: Rc<FakeSource>, query: &str) -> Runtime<AppState> {
    let source_trait: Rc<dyn GifSource> = source;
    let mut state = AppState {
        query: TextEdit::new(query),
        source: source_trait,
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&combo));
    runtime.frame(1.0 / 60.0);
    runtime
}

#[test]
fn a_launch_query_focuses_the_first_result_so_enter_copies() {
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::new(Vec::new()));
    let state = AppState {
        mode: Mode::Search,
        query: TextEdit::new("cats"),
        items: vec![item("first")],
        source,
        ..AppState::default()
    };
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);

    let expected = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(expected.as_str())
    );
}

fn press_enter(runtime: &mut Runtime<AppState>) {
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);
}

fn frame(runtime: &mut Runtime<AppState>) {
    runtime.frame(1.0 / 60.0);
}

fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .expect("footer hints exist")
}

#[test]
fn enter_shows_searching_then_loads_page_one_and_moves_focus_to_the_grid() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    press_enter(&mut runtime);
    assert!(
        footer_text(&runtime).contains("Searching “cats”…"),
        "loading status: {}",
        footer_text(&runtime)
    );

    frame(&mut runtime);
    assert_eq!(fake.calls(), [("cats".to_string(), 1, DEFAULT_PER_PAGE)]);
    assert_eq!(runtime.state.items.len(), 1);
    assert_eq!(runtime.state.items[0].id, "a");
    assert_eq!(runtime.state.mode, Mode::Search);
    let first = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(first.as_str())
    );
    let copy = runtime.state.config.keybinds.get(Action::Copy)[0].render();
    assert!(
        footer_text(&runtime).contains(&format!("[{copy}]")),
        "hints returned"
    );
}

#[test]
fn a_second_search_replaces_the_grid() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["cat"], false)),
        Ok(page(&["dog"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);
    frame(&mut runtime);
    assert_eq!(runtime.state.items[0].id, "cat");

    runtime.update(|state, _| state.query = TextEdit::new("dogs"));
    runtime.frame(0.0);
    let (x, y) = runtime.find("search").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    press_enter(&mut runtime);
    frame(&mut runtime);

    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["dog"], "new results replace old ones");
    assert_eq!(
        fake.calls(),
        [
            ("cats".to_string(), 1, DEFAULT_PER_PAGE),
            ("dogs".to_string(), 1, DEFAULT_PER_PAGE)
        ]
    );
}

#[test]
fn a_stale_generation_response_is_dropped() {
    let mut state = AppState {
        generation: 3,
        items: vec![item("old")],
        ..AppState::default()
    };

    let applied = app::apply_page(
        &mut state,
        2,
        1,
        Ok(page(&["new"], false)),
        0.0,
        &mut Tx::default(),
    );

    assert!(!applied, "old generation rejected");
    assert_eq!(state.items[0].id, "old");
}

#[test]
fn a_failed_search_reports_in_the_footer_and_keeps_the_search_focus() {
    let fake = Rc::new(FakeSource::new(vec![Err(KlipyError::message("boom"))]));
    let mut runtime = runtime_with(fake, "cats");

    press_enter(&mut runtime);
    frame(&mut runtime);

    assert!(
        footer_text(&runtime).contains("Search failed: boom"),
        "got {}",
        footer_text(&runtime)
    );
    assert_eq!(runtime.presented_focus_key(), Some("search"));
}

#[test]
fn the_visible_bottom_row_loads_exactly_one_more_page() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&["b"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);

    for _ in 0..10 {
        frame(&mut runtime);
    }

    assert_eq!(
        fake.calls(),
        [
            ("cats".to_string(), 1, DEFAULT_PER_PAGE),
            ("cats".to_string(), 2, DEFAULT_PER_PAGE)
        ],
        "exactly one extra page"
    );
    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"], "later pages append");
    assert!(!runtime.state.has_next);
    let copy = runtime.state.config.keybinds.get(Action::Copy)[0].render();
    assert!(
        footer_text(&runtime).contains(&format!("[{copy}]")),
        "hints returned"
    );
}

#[test]
fn has_next_false_never_requests_another_page() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);

    for _ in 0..20 {
        frame(&mut runtime);
    }

    assert_eq!(fake.calls().len(), 1);
}

#[test]
fn an_empty_first_page_shows_no_results() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&[], false))]));
    let mut runtime = runtime_with(fake, "cats");

    press_enter(&mut runtime);
    frame(&mut runtime);

    assert!(runtime.state.items.is_empty());
    assert!(footer_text(&runtime).contains("No results."));
}

#[test]
fn an_empty_later_page_stops_pagination_and_restores_the_hints() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&[], true)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);

    for _ in 0..10 {
        frame(&mut runtime);
    }

    assert_eq!(fake.calls().len(), 2);
    assert!(!runtime.state.has_next, "pagination stopped");
    let hints = footer_text(&runtime);
    let copy = runtime.state.config.keybinds.get(Action::Copy)[0].render();
    assert!(
        hints.contains(&format!("[{copy}]")),
        "hints are back: {hints:?}"
    );
    assert!(!hints.contains("Loading"), "no loading status: {hints:?}");
}

#[test]
fn a_blank_query_and_enter_stays_home_without_a_request() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&[], false))]));
    let mut runtime = runtime_with(fake.clone(), "");

    press_enter(&mut runtime);
    frame(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(fake.calls().is_empty());
}

#[test]
fn emptying_the_field_in_search_mode_returns_home_without_a_request() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);
    frame(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Search);

    runtime.update(|state, _| state.query = TextEdit::new(""));
    for _ in 0..3 {
        frame(&mut runtime);
    }

    assert_eq!(runtime.state.mode, Mode::Home);
    assert_eq!(fake.calls().len(), 1, "no new request");
}

#[test]
fn a_landed_page_downloads_its_visible_sm_thumbnails_lazily() {
    let url = "https://example.test/a-sm.gif";
    let mut result = item("a");
    result.thumb.url = url.to_string();
    let fake = Rc::new(FakeSource::new(vec![Ok(Page {
        items: vec![result],
        has_next: false,
    })]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    press_enter(&mut runtime);
    frame(&mut runtime);
    assert!(
        fake.downloads.borrow().is_empty(),
        "landing a page does not download anything eagerly"
    );

    frame(&mut runtime);
    assert_eq!(
        *fake.downloads.borrow(),
        [url],
        "the visible sm thumbnail is fetched through the source on the next tick"
    );
    assert!(
        runtime
            .state
            .media
            .as_ref()
            .unwrap()
            .requested()
            .contains(&format!("remote:{url}")),
        "the media path requested the visible thumbnail"
    );
}

#[test]
fn clearing_the_query_restores_the_library_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "saved",
            "Saved",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["remote"], false))]));
    let source: Rc<dyn GifSource> = fake.clone();
    let mut state = AppState {
        query: TextEdit::new("cats"),
        source,
        library: Some(library),
        ..AppState::default()
    };
    app::refresh_home(&mut state);
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&combo));
    runtime.frame(1.0 / 60.0);
    press_enter(&mut runtime);
    frame(&mut runtime);
    let ids = |runtime: &Runtime<AppState>| -> Vec<String> {
        runtime
            .state
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect()
    };
    assert_eq!(ids(&runtime), ["remote"]);

    runtime.update(|state, _| state.query = TextEdit::new(""));
    for _ in 0..3 {
        frame(&mut runtime);
    }

    assert_eq!(ids(&runtime), ["saved"], "the library grid is restored");
}

#[test]
fn a_new_search_resets_the_scroll_to_the_top() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path().join("library")).unwrap();
    for index in 0..200u64 {
        library
            .add_bytes(
                &format!("g{index:03}"),
                &format!("g{index:03}"),
                Kind::Gif,
                1,
                1,
                Source::Remote,
                index,
                false,
                b"gif",
            )
            .unwrap();
    }
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["remote"], false))]));
    let source: Rc<dyn GifSource> = fake;
    let mut state = AppState {
        library: Some(library),
        source,
        ..AppState::default()
    };
    app::refresh_home(&mut state);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant("grid", 0.0, 20.0 * media::row_height(app::WINDOW_SIZE.0));
    });
    for _ in 0..4 {
        frame(&mut runtime);
    }
    assert!(runtime.state.scroll_y > 0.0, "the library scrolled");

    let focus_search = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&focus_search));
    frame(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Text("g".into()),
        mods: Mods::default(),
    });
    frame(&mut runtime);
    assert!(
        runtime.state.scroll_y > 0.0,
        "the filter matched the whole library, so the offset stayed"
    );

    press_enter(&mut runtime);
    frame(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Search);
    assert_eq!(
        runtime.state.scroll_y, 0.0,
        "a new search shows its results from the top"
    );
}

#[test]
fn the_search_footer_hides_delete_rename_and_import() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = search_with_library(dir.path(), vec![item("remote")]);
    let hints = footer_text(&runtime);
    let keybinds = &runtime.state.config.keybinds;

    for action in [Action::Delete, Action::Rename, Action::Import] {
        let combo = keybinds.get(action)[0].render();
        assert!(
            !hints.contains(&format!("[{combo}]")),
            "{} is hidden on search results: {hints:?}",
            action.name()
        );
    }
    for action in [Action::Copy, Action::FocusSearch, Action::Quit] {
        let combo = keybinds.get(action)[0].render();
        assert!(
            hints.contains(&format!("[{combo}]")),
            "{} is shown on search results: {hints:?}",
            action.name()
        );
    }
}

#[test]
fn the_search_footer_labels_quit_as_back() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = search_with_library(dir.path(), vec![item("remote")]);
    let hints = footer_text(&runtime);
    let quit = runtime.state.config.keybinds.get(Action::Quit)[0].render();

    assert!(hints.contains(&format!("[{quit}] back")), "{hints:?}");
    assert!(!hints.contains(&format!("[{quit}] quit")), "{hints:?}");
}

/// A search-mode runtime over a throwaway library holding one saved item, with the first
/// result focused.
fn search_with_library(dir: &Path, items: Vec<GifResult>) -> Runtime<AppState> {
    let mut library = Library::open(dir).unwrap();
    library
        .add_bytes(
            "saved",
            "Saved",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::new(Vec::new()));
    let mut state = AppState {
        mode: Mode::Search,
        query: TextEdit::new("cats"),
        items,
        source,
        library: Some(library),
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime
}

#[test]
fn escape_on_klipy_results_returns_to_the_home_library() {
    let dir = tempfile::tempdir().unwrap();
    let results = (0..200)
        .map(|index| item(&format!("r{index:03}")))
        .collect();
    let mut runtime = search_with_library(dir.path(), results);
    assert_eq!(runtime.presented_focus_key().as_deref(), Some("cell-r000"));
    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant("grid", 0.0, 20.0 * media::row_height(app::WINDOW_SIZE.0));
    });
    for _ in 0..4 {
        frame(&mut runtime);
    }
    assert!(runtime.state.scroll_y > 0.0, "the results scrolled");

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    frame(&mut runtime);
    assert_eq!(runtime.state.scroll_y, 0.0, "home starts at the top");
    frame(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(runtime.state.query.text.is_empty(), "the query is cleared");
    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(ids, ["saved"], "the full library is back");
    let first = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(first.as_str()),
        "focus lands on the library grid"
    );
    assert!(
        !runtime.state.quit_requested,
        "leaving search does not quit"
    );
}

#[test]
fn three_escapes_from_a_klipy_query_reach_quit() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = search_with_library(dir.path(), vec![item("remote")]);
    let focus_search = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&focus_search));
    frame(&mut runtime);
    assert_eq!(runtime.presented_focus_key(), Some("search"));

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        frame(&mut runtime);
    }
    assert_eq!(runtime.state.mode, Mode::Search, "Esc 1 leaves the input");
    assert_eq!(runtime.state.query.text, "cats", "Esc 1 keeps the query");
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("cell-remote"),
        "Esc 1 focuses the results grid"
    );
    assert!(!runtime.state.quit_requested);

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        frame(&mut runtime);
    }
    assert_eq!(runtime.state.mode, Mode::Home, "Esc 2 returns home");
    assert!(!runtime.state.quit_requested);

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        frame(&mut runtime);
    }
    assert!(runtime.state.quit_requested, "Esc 3 quits");
}

#[test]
fn a_rebound_quit_goes_back_from_klipy_results_and_escape_no_longer_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = search_with_library(dir.path(), vec![item("remote")]);
    runtime.update(|state, _| {
        state
            .config
            .keybinds
            .set(Action::Quit, vec![Combo::parse("q").unwrap()]);
    });
    frame(&mut runtime);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("cell-remote")
    );

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    frame(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Search, "Escape is no longer back");

    runtime.key(KeyEvent {
        key: Key::Text("q".into()),
        mods: Mods::default(),
    });
    frame(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Home, "the rebound quit goes back");
    assert!(!runtime.state.quit_requested);
}

#[test]
fn the_search_box_keeps_focus_while_page_one_loads() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    press_enter(&mut runtime);

    assert!(fake.calls().is_empty(), "page 1 has not run yet");
    assert!(footer_text(&runtime).contains("Searching “cats”…"));
    assert_eq!(runtime.presented_focus_key(), Some("search"));
}

#[test]
fn loading_more_shows_between_the_page_two_request_and_its_arrival() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&["b"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);

    let mut seen = false;
    for _ in 0..10 {
        frame(&mut runtime);
        if runtime.state.request.as_ref().is_some_and(|r| r.page == 2) {
            assert_eq!(fake.calls().len(), 1, "page 2 is queued, not run");
            assert_eq!(footer_text(&runtime), "Loading more gifs…");
            seen = true;
            break;
        }
    }
    assert!(seen, "page 2 was requested");

    for _ in 0..3 {
        frame(&mut runtime);
    }
    assert_eq!(fake.calls().len(), 2);
    assert!(!footer_text(&runtime).contains("Loading more gifs…"));
}

#[test]
fn typing_in_the_search_box_on_results_waits_for_enter() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a", "b"], false)),
        Ok(page(&["c"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cat");
    press_enter(&mut runtime);
    frame(&mut runtime);
    let results = runtime.state.items.clone();
    let (x, y) = runtime.find("search").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    frame(&mut runtime);
    runtime.update(|state, _| {
        let end = state.query.text.len();
        state.query.set_selection(end, end);
    });
    frame(&mut runtime);

    runtime.key(KeyEvent {
        key: Key::Text("s".into()),
        mods: Mods::default(),
    });
    for _ in 0..5 {
        frame(&mut runtime);
    }

    assert_eq!(runtime.state.query.text, "cats");
    assert_eq!(runtime.state.mode, Mode::Search);
    let ids = |items: &[GifResult]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&runtime.state.items), ids(&results));
    assert_eq!(fake.calls().len(), 1, "no request while typing");

    press_enter(&mut runtime);
    frame(&mut runtime);
    assert_eq!(
        fake.calls().last(),
        Some(&("cats".to_string(), 1, DEFAULT_PER_PAGE))
    );
}

#[test]
fn repeated_bottom_row_visibility_while_page_two_is_pending_requests_it_once() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&["b"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    press_enter(&mut runtime);
    frame(&mut runtime);
    assert_eq!(fake.calls().len(), 1);

    // The bottom row's `on_visible` handler, fired again while page 2 waits. `request` is one
    // slot, so this guards against a queue of requests rather than today's code.
    for _ in 0..3 {
        runtime.update(|state, _| state.request_next_page());
    }
    for _ in 0..10 {
        frame(&mut runtime);
    }

    assert_eq!(
        fake.calls(),
        [
            ("cats".to_string(), 1, DEFAULT_PER_PAGE),
            ("cats".to_string(), 2, DEFAULT_PER_PAGE)
        ]
    );
}
