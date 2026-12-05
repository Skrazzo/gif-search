//! Search submission, focus handoff, failures and pagination. Fake source only.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::config::DEFAULT_PER_PAGE;
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::{Kind, Library, Source};
use gif_search::ui::grid;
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
    assert!(footer_text(&runtime).contains("Copy"), "hints returned");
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
    assert!(footer_text(&runtime).contains("Copy"), "hints returned");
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
    assert!(hints.contains("Copy"), "hints are back: {hints:?}");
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
        .add_bytes("saved", "Saved", Kind::Gif, 1, 1, Source::Remote, 1, b"gif")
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
