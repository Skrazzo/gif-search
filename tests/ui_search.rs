//! Debounced search, focus handoff, failures and pagination. Fake source only.

mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::{Mutex, mpsc};

use common::{footer_text, key_event};
use gif_search::app::{self, AppState, Mode, view};
use gif_search::config::DEFAULT_GRID_MIN_SIDE;
use gif_search::config::DEFAULT_PER_PAGE;
use gif_search::keybinds::{Action, Combo};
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

fn frame(runtime: &mut Runtime<AppState>) {
    runtime.frame(1.0 / 60.0);
}

/// Advances until `fake` records one more call (the debounce fired and the request ran),
/// then settles the landed page. Panics when nothing fires in a bounded wait.
fn fire_debounce(runtime: &mut Runtime<AppState>, fake: &FakeSource) {
    wait_for_calls(runtime, fake, fake.calls().len() + 1);
    for _ in 0..4 {
        frame(runtime);
    }
}

/// Advances until `fake` has recorded `want` calls. Returns as soon as the request runs,
/// before any follow-up page can fire, so pagination tests can catch the queued state.
fn wait_for_calls(runtime: &mut Runtime<AppState>, fake: &FakeSource, want: usize) {
    for _ in 0..240 {
        frame(runtime);
        if fake.calls().len() >= want {
            break;
        }
    }
    assert!(
        fake.calls().len() >= want,
        "the debounced search fired within ~4s"
    );
}

fn press_enter(runtime: &mut Runtime<AppState>) {
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(1.0 / 60.0);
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

#[test]
fn debounced_typing_shows_searching_then_loads_page_one_and_defocuses() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    assert!(
        !footer_text(&runtime).contains("Searching"),
        "no status while the debounce waits: {}",
        footer_text(&runtime)
    );
    assert_eq!(runtime.presented_focus_key(), Some("search"));

    let before = fake.calls().len();
    let mut saw_searching = false;
    for _ in 0..240 {
        frame(&mut runtime);
        if footer_text(&runtime).contains("Searching “cats”…") {
            saw_searching = true;
            assert_eq!(runtime.presented_focus_key(), Some("search"));
        }
        if fake.calls().len() > before {
            break;
        }
    }
    assert!(
        saw_searching,
        "the loading status painted before page 1 ran"
    );
    assert_eq!(fake.calls(), [("cats".to_string(), 1, DEFAULT_PER_PAGE)]);

    for _ in 0..4 {
        frame(&mut runtime);
    }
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
fn enter_defocuses_to_the_grid_without_searching_and_the_pending_search_still_fires() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    press_enter(&mut runtime);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("grid"),
        "Enter leaves the search box for the grid"
    );
    assert!(fake.calls().is_empty(), "Enter never searches");

    fire_debounce(&mut runtime, &fake);
    assert_eq!(fake.calls(), [("cats".to_string(), 1, DEFAULT_PER_PAGE)]);
    assert_eq!(runtime.state.items.len(), 1);
    let landed = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(landed.as_str())
    );
}

#[test]
fn enter_with_an_empty_query_defocuses_without_searching() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "");

    press_enter(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(fake.calls().is_empty());
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("grid"),
        "focus left the box for the grid"
    );
}

#[test]
fn debounced_search_shows_library_hits_first_in_manifest_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "cat-nap",
            "cat-nap",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    library
        .add_bytes(
            "concatenate",
            "concatenate",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            2,
            false,
            b"gif",
        )
        .unwrap();
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["remote"], false))]));
    let source: Rc<dyn GifSource> = fake.clone();
    let mut state = AppState {
        query: TextEdit::new("cat"),
        source,
        library: Some(library),
        ..AppState::default()
    };
    app::refresh_home(&mut state);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&combo));
    runtime.frame(1.0 / 60.0);

    fire_debounce(&mut runtime, &fake);

    assert_eq!(fake.calls(), [("cat".to_string(), 1, DEFAULT_PER_PAGE)]);
    let ids: Vec<&str> = runtime
        .state
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    // Manifest order is most-recent-first: `concatenate` was added last.
    assert_eq!(ids, ["concatenate", "cat-nap", "remote"]);
    assert!(
        runtime.state.items[0].file.is_some() && runtime.state.items[2].file.is_none(),
        "library hits first, remote results after"
    );
    let landed = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(landed.as_str()),
        "results land with the grid focused"
    );
}

#[test]
fn clearing_mid_pending_cancels_and_retyping_waits_the_full_debounce() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], false)),
        Ok(page(&["a"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "");
    runtime.key(KeyEvent {
        key: Key::Text("cats".into()),
        mods: Mods::default(),
    });
    for _ in 0..10 {
        runtime.frame(1.0 / 60.0);
    }
    // Clearing well before the debounce elapses cancels the pending search.
    runtime.update(|state, _| state.query = TextEdit::new(""));
    for _ in 0..120 {
        frame(&mut runtime);
    }
    assert!(
        fake.calls().is_empty(),
        "clearing mid-pending cancels the search"
    );

    // Retyping waits the full debounce again instead of firing at once.
    let focus = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&focus));
    frame(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Text("cats".into()),
        mods: Mods::default(),
    });
    for _ in 0..30 {
        frame(&mut runtime);
    }
    assert!(
        fake.calls().is_empty(),
        "half a debounce after retyping, still nothing"
    );
    fire_debounce(&mut runtime, &fake);
    assert_eq!(fake.calls(), [("cats".to_string(), 1, DEFAULT_PER_PAGE)]);
}

#[test]
fn the_configured_debounce_controls_the_wait() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "");
    runtime.update(|state, _| state.config.debounce_ms = 60);
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Text("cats".into()),
        mods: Mods::default(),
    });
    let mut fired_within_half_a_second = false;
    for _ in 0..30 {
        frame(&mut runtime);
        if !fake.calls().is_empty() {
            fired_within_half_a_second = true;
            break;
        }
    }
    assert!(
        fired_within_half_a_second,
        "a 60ms debounce fires long before the 1s default would"
    );

    let slow = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(slow.clone(), "");
    runtime.update(|state, _| state.config.debounce_ms = 100_000);
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Text("cats".into()),
        mods: Mods::default(),
    });
    for _ in 0..120 {
        frame(&mut runtime);
    }
    assert!(
        slow.calls().is_empty(),
        "a huge debounce suppresses the search past two seconds"
    );
    assert_eq!(runtime.state.mode, Mode::Home);
}

#[test]
fn opening_settings_with_a_pending_search_cancels_it() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&["a"], false))]));
    let mut runtime = runtime_with(fake.clone(), "");
    runtime.key(KeyEvent {
        key: Key::Text("cats".into()),
        mods: Mods::default(),
    });
    for _ in 0..10 {
        runtime.frame(1.0 / 60.0);
    }
    // Open Settings before the debounce elapses.
    runtime.key(KeyEvent {
        key: Key::Text(",".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }
    assert!(runtime.find("settings-card").is_some(), "settings open");
    for _ in 0..120 {
        frame(&mut runtime);
    }
    assert!(
        fake.calls().is_empty(),
        "nothing fires behind the open Settings modal"
    );
    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(runtime.find("settings-card").is_some());
}

#[test]
fn remote_cells_render_at_reduced_opacity_while_library_cells_stay_opaque() {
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
    let mut saved = item("saved");
    saved.file = Some(dir.path().join("saved.gif"));
    let mut runtime = search_with_library(dir.path(), vec![saved, item("remote")]);
    for _ in 0..4 {
        frame(&mut runtime);
    }

    let cells: Vec<(String, f32)> = runtime
        .elements()
        .into_iter()
        .filter_map(|element| {
            let key = element.key?;
            if key.starts_with("cell-") && !key.ends_with("-image") && !key.contains("spacer") {
                Some((key, element.opacity))
            } else {
                None
            }
        })
        .collect();
    let opacity = |id: &str| {
        cells
            .iter()
            .find(|(key, _)| key == &format!("cell-{id}"))
            .map(|(_, opacity)| *opacity)
            .unwrap_or_else(|| panic!("cell-{id} exists: {cells:?}"))
    };
    assert_eq!(opacity("saved"), 1.0, "library cells stay opaque");
    // The spec pins 0.85: compare the literal, not the production constant, so a
    // mutated default fails here.
    assert!(
        (opacity("remote") - 0.85).abs() < 0.01,
        "remote cells dim to 0.85: {cells:?}"
    );
}

#[test]
fn a_second_search_replaces_the_grid_and_keeps_library_hits_first() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["cat"], false)),
        Ok(page(&["dog"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    fire_debounce(&mut runtime, &fake);
    assert_eq!(runtime.state.items[0].id, "cat");

    runtime.update(|state, _| state.query = TextEdit::new("dogs"));
    runtime.frame(0.0);
    let (x, y) = runtime.find("search").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    fire_debounce(&mut runtime, &fake);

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
fn a_failed_search_reports_in_the_footer_and_defocuses_to_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    library
        .add_bytes(
            "cats-saved",
            "cats saved",
            Kind::Gif,
            1,
            1,
            Source::Remote,
            1,
            false,
            b"gif",
        )
        .unwrap();
    let fake = Rc::new(FakeSource::new(vec![Err(KlipyError::message("boom"))]));
    let source: Rc<dyn GifSource> = fake.clone();
    let mut state = AppState {
        query: TextEdit::new("cats"),
        source,
        library: Some(library),
        ..AppState::default()
    };
    app::refresh_home(&mut state);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    runtime.key(key_event(&combo));
    runtime.frame(1.0 / 60.0);

    fire_debounce(&mut runtime, &fake);

    assert!(
        footer_text(&runtime).contains("Search failed: boom"),
        "got {}",
        footer_text(&runtime)
    );
    let landed = grid::cell_key(&runtime.state.items[0]);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some(landed.as_str()),
        "failures still hand focus to the grid"
    );
    assert_eq!(
        runtime.state.query.text, "cats",
        "the query stays for editing"
    );
    assert_eq!(
        runtime.state.items.len(),
        1,
        "the grid keeps the library hits"
    );
    assert_eq!(runtime.state.items[0].id, "cats-saved");
}

#[test]
fn the_visible_bottom_row_loads_exactly_one_more_page() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&["b"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    wait_for_calls(&mut runtime, &fake, 1);
    frame(&mut runtime);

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
    wait_for_calls(&mut runtime, &fake, 1);

    for _ in 0..20 {
        frame(&mut runtime);
    }

    assert_eq!(fake.calls().len(), 1);
}

#[test]
fn an_empty_first_page_shows_no_results() {
    let fake = Rc::new(FakeSource::new(vec![Ok(page(&[], false))]));
    let mut runtime = runtime_with(fake.clone(), "cats");

    fire_debounce(&mut runtime, &fake);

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
    fire_debounce(&mut runtime, &fake);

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
    fire_debounce(&mut runtime, &fake);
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

    // The request firing (not the landing) ends the wait: the landing frame must not
    // have downloaded anything yet; the visible thumbnail follows on the next tick.
    wait_for_calls(&mut runtime, &fake, 1);
    assert!(
        fake.downloads.borrow().is_empty(),
        "landing a page downloads nothing eagerly"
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
    fire_debounce(&mut runtime, &fake);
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
    let source: Rc<dyn GifSource> = fake.clone();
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
        tx.scroll_to_instant(
            "grid",
            0.0,
            20.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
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

    fire_debounce(&mut runtime, &fake);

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
        tx.scroll_to_instant(
            "grid",
            0.0,
            20.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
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

    let mut saw_searching = false;
    for _ in 0..240 {
        frame(&mut runtime);
        if footer_text(&runtime).contains("Searching “cats”…") {
            saw_searching = true;
            assert_eq!(runtime.presented_focus_key(), Some("search"));
            break;
        }
    }
    assert!(saw_searching, "page 1 shows its loading status first");
    assert!(
        fake.calls().len() <= 1,
        "the request runs right after the status paints"
    );
}

#[test]
fn loading_more_shows_between_the_page_two_request_and_its_arrival() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a"], true)),
        Ok(page(&["b"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cats");
    wait_for_calls(&mut runtime, &fake, 1);
    frame(&mut runtime);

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
fn typing_in_the_search_box_restarts_the_debounce_instead_of_changing_the_grid() {
    let fake = Rc::new(FakeSource::new(vec![
        Ok(page(&["a", "b"], false)),
        Ok(page(&["c"], false)),
    ]));
    let mut runtime = runtime_with(fake.clone(), "cat");
    fire_debounce(&mut runtime, &fake);
    let results = runtime.state.items.clone();
    // Back in the box to keep typing: the grid keeps showing the landed results.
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

    fire_debounce(&mut runtime, &fake);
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
    wait_for_calls(&mut runtime, &fake, 1);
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

/// A background-capable fake: thread-safe calls, canned pages, and an optional
/// gate that parks the next worker so staleness is deterministic.
#[derive(Clone)]
struct BackgroundFake {
    inner: Arc<BackgroundInner>,
}

struct BackgroundInner {
    calls: Mutex<Vec<(String, u32, u32)>>,
    responses: Mutex<VecDeque<Result<Page, KlipyError>>>,
    gate: Mutex<Option<mpsc::Receiver<()>>>,
    downloads: Mutex<Vec<String>>,
}

impl BackgroundFake {
    fn new(responses: Vec<Result<Page, KlipyError>>) -> Self {
        Self {
            inner: Arc::new(BackgroundInner {
                calls: Mutex::new(Vec::new()),
                responses: Mutex::new(responses.into()),
                gate: Mutex::new(None),
                downloads: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Parks the next worker until the sender is dropped.
    fn park(&self, gate: mpsc::Receiver<()>) {
        *self.inner.gate.lock().unwrap() = Some(gate);
    }

    fn calls(&self) -> Vec<(String, u32, u32)> {
        self.inner.calls.lock().unwrap().clone()
    }

    fn download_calls(&self) -> Vec<String> {
        self.inner.downloads.lock().unwrap().clone()
    }
}

impl GifSource for BackgroundFake {
    fn background(&self) -> Option<Box<dyn GifSource + Send>> {
        Some(Box::new(self.clone()))
    }

    fn search(&self, query: &str, page: u32, per_page: u32) -> Result<Page, KlipyError> {
        self.inner
            .calls
            .lock()
            .unwrap()
            .push((query.to_string(), page, per_page));
        if let Some(gate) = self.inner.gate.lock().unwrap().take() {
            let _ = gate.recv();
        }
        self.inner
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(Page::default()))
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.inner.downloads.lock().unwrap().push(url.to_string());
        Ok(vec![1, 2, 3])
    }
}

fn runtime_with_background(source: BackgroundFake, query: &str) -> Runtime<AppState> {
    let source_trait: Rc<dyn GifSource> = Rc::new(source);
    let mut state = AppState {
        query: TextEdit::new(query),
        source: source_trait,
        ..AppState::default()
    };
    state.config.debounce_ms = 0;
    app::setup(&mut state, Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.update(|state, _| {
        state.initial_focus = false;
        state.query.focused = true;
    });
    frame(&mut runtime);
    runtime
}

#[test]
fn a_page_that_lands_after_leaving_search_is_discarded() {
    let (_gate_tx, gate_rx) = mpsc::channel::<()>();
    let fake = BackgroundFake::new(vec![Ok(page(&["late"], false))]);
    fake.park(gate_rx);
    let mut runtime = runtime_with_background(fake.clone(), "cats");

    // The request fired and the worker parked behind the gate.
    for _ in 0..240 {
        frame(&mut runtime);
        if fake.calls().len() >= 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(fake.calls().len(), 1, "the worker started");

    // Emptying the query returns home; the in-flight page is now stale.
    runtime.update(|state, _| state.query.text.clear());
    frame(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Home);

    // Release the worker: its page must not come back.
    drop(_gate_tx);
    for _ in 0..120 {
        frame(&mut runtime);
    }
    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(
        runtime.state.items.is_empty(),
        "the late page was discarded"
    );
    assert!(runtime.state.status.is_none(), "no stale status");
}

#[test]
fn a_repeated_bottom_row_signal_while_page_two_is_in_flight_requests_it_once() {
    let fake = BackgroundFake::new(vec![Ok(page(&["a"], true)), Ok(page(&["b"], false))]);
    let mut runtime = runtime_with_background(fake.clone(), "cats");

    // Land page 1.
    for _ in 0..240 {
        frame(&mut runtime);
        if runtime.state.page == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(runtime.state.page, 1);
    assert_eq!(fake.calls().len(), 1);

    // Park page 2's worker so the job stays in flight.
    let (_gate_tx, gate_rx) = mpsc::channel::<()>();
    fake.park(gate_rx);
    runtime.update(|state, _| state.request_next_page());
    for _ in 0..240 {
        frame(&mut runtime);
        if fake.calls().len() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(fake.calls().len(), 2, "page 2 is in flight");

    // A repeated bottom-row signal must not queue a duplicate.
    runtime.update(|state, _| state.request_next_page());
    assert!(
        runtime.state.request.is_none(),
        "no duplicate queued while in flight"
    );

    drop(_gate_tx);
    for _ in 0..240 {
        frame(&mut runtime);
        if fake.calls().len() >= 2 && runtime.state.search_job.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        fake.calls(),
        [
            ("cats".to_string(), 1, DEFAULT_PER_PAGE),
            ("cats".to_string(), 2, DEFAULT_PER_PAGE)
        ]
    );
    for _ in 0..10 {
        frame(&mut runtime);
    }
    assert_eq!(fake.calls().len(), 2, "no duplicate page 2 ran");
}

#[test]
fn a_landed_thumbnail_is_downloaded_once() {
    let url = "https://example.test/thumb-sm.gif";
    let mut gif = item("a");
    gif.thumb.url = url.to_string();
    let fake = BackgroundFake::new(vec![Ok(Page {
        items: vec![gif],
        has_next: false,
    })]);
    let mut runtime = runtime_with_background(fake.clone(), "cats");

    for _ in 0..240 {
        frame(&mut runtime);
        if runtime.state.page == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(runtime.state.page, 1);

    for _ in 0..240 {
        frame(&mut runtime);
        if !fake.download_calls().is_empty() {
            for _ in 0..30 {
                frame(&mut runtime);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        fake.download_calls(),
        [url.to_string()],
        "the visible thumbnail is fetched exactly once"
    );
}

#[test]
fn finishing_an_import_discards_a_parked_search_page() {
    let (_gate_tx, gate_rx) = mpsc::channel::<()>();
    let fake = BackgroundFake::new(vec![Ok(page(&["remote"], false))]);
    fake.park(gate_rx);
    let mut runtime = runtime_with_background(fake.clone(), "cats");

    for _ in 0..240 {
        frame(&mut runtime);
        if fake.calls().len() >= 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(fake.calls().len(), 1, "the search worker started");
    assert_eq!(runtime.state.mode, Mode::Search);

    runtime.update(|state, _| state.open_import());
    assert_eq!(runtime.state.mode, Mode::Import);
    runtime.update(|state, _| {
        state.import_running = true;
        state.import_progress = Some((1, 1));
    });
    frame(&mut runtime);
    assert_eq!(runtime.state.mode, Mode::Home);

    drop(_gate_tx);
    for _ in 0..240 {
        frame(&mut runtime);
        if runtime.state.search_job.is_none() && fake.calls().len() >= 1 {
            for _ in 0..10 {
                frame(&mut runtime);
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(
        runtime.state.query.text.is_empty(),
        "Home is not filtered by the old query"
    );
    assert!(
        runtime.state.items.is_empty(),
        "the parked search page was discarded"
    );
    assert!(runtime.state.status.is_some(), "the import status survives");
}

#[test]
fn search_and_thumbnail_io_run_off_the_ui_thread() {
    use std::sync::mpsc::{self, Sender};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    #[derive(Clone)]
    struct RecordingSource(Sender<(&'static str, ThreadId)>);
    impl GifSource for RecordingSource {
        fn background(&self) -> Option<Box<dyn GifSource + Send>> {
            Some(Box::new(self.clone()))
        }

        fn search(&self, _: &str, _: u32, _: u32) -> Result<Page, KlipyError> {
            self.0.send(("search", thread::current().id())).unwrap();
            let mut gif = item("remote");
            gif.thumb.url = "https://example.invalid/thumb.gif".into();
            Ok(Page {
                items: vec![gif],
                has_next: false,
            })
        }

        fn download(&self, _: &str) -> Result<Vec<u8>, KlipyError> {
            self.0.send(("thumbnail", thread::current().id())).unwrap();
            Err(KlipyError::message("fixture download failed"))
        }
    }

    let ui_thread = thread::current().id();
    let (sender, receiver) = mpsc::channel();
    let mut state = AppState {
        source: Rc::new(RecordingSource(sender)),
        query: TextEdit::new("remote"),
        ..AppState::default()
    };
    state.config.debounce_ms = 0;
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 1.0));
    runtime.poll = Some(app::poll);
    runtime.update(|state, _| {
        state.initial_focus = false;
        state.query.focused = true;
    });
    frame(&mut runtime);
    assert_eq!(
        runtime.state.mode,
        Mode::Search,
        "the configured wait is bypassed"
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    for expected in ["search", "thumbnail"] {
        let (operation, worker) = loop {
            frame(&mut runtime);
            if let Ok(event) = receiver.try_recv() {
                break event;
            }
            assert!(Instant::now() < deadline, "{expected} did not run");
            thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(operation, expected);
        assert_ne!(worker, ui_thread, "{operation} blocked the UI thread");
    }
}

/// A background transport whose worker panics instead of answering.
#[derive(Clone)]
struct PanickingSource;

impl GifSource for PanickingSource {
    fn background(&self) -> Option<Box<dyn GifSource + Send>> {
        Some(Box::new(self.clone()))
    }

    fn search(&self, _: &str, _: u32, _: u32) -> Result<Page, KlipyError> {
        panic!("boom");
    }

    fn download(&self, _: &str) -> Result<Vec<u8>, KlipyError> {
        Err(KlipyError::message("no downloads in this test"))
    }
}

#[test]
fn a_panicking_search_worker_still_wakes_the_ui() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    let wakes = Arc::new(AtomicUsize::new(0));
    let waker_wakes = wakes.clone();
    let mut state = AppState {
        source: Rc::new(PanickingSource),
        query: TextEdit::new("remote"),
        ..AppState::default()
    };
    state.config.debounce_ms = 0;
    app::setup(
        &mut state,
        Arc::new(move || {
            waker_wakes.fetch_add(1, Ordering::SeqCst);
        }),
    );
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 1.0));
    runtime.poll = Some(app::poll);
    runtime.update(|state, _| {
        state.initial_focus = false;
        state.query.focused = true;
    });
    frame(&mut runtime);

    // The worker panicked; poll must still drain the dead slot and report it.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        frame(&mut runtime);
        if runtime.state.search_job.is_none()
            && runtime.state.status.as_deref() == Some("Search failed: network worker stopped")
        {
            break;
        }
        assert!(Instant::now() < deadline, "a dead worker never drained");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        wakes.load(Ordering::SeqCst) >= 1,
        "the panic still woke the UI"
    );
}
