//! App shell: grid maths, selection, filtering and the footer.

use std::cell::RefCell;
use std::rc::Rc;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::keybinds::{Action, Combo, ComboKey, Keybinds};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::ui::{footer, grid};
use rune::{Cursor, Env, Key, KeyEvent, Mods, Runtime, TextEdit};

#[derive(Default)]
struct FakeSource {
    calls: RefCell<Vec<String>>,
}

impl GifSource for FakeSource {
    fn search(&self, query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        self.calls.borrow_mut().push(query.to_string());
        Ok(Page::default())
    }
}

fn item(id: &str, title: &str) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: title.to_string(),
        ..GifResult::default()
    }
}

fn state_with(items: Vec<GifResult>) -> AppState {
    AppState {
        items,
        mode: Mode::Home,
        ..AppState::default()
    }
}

fn runtime(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(0.0);
    runtime
}

fn key(runtime: &mut Runtime<AppState>, key: Key, mods: Mods) {
    press(runtime, KeyEvent { key, mods });
}

fn press(runtime: &mut Runtime<AppState>, event: KeyEvent) {
    runtime.key(event);
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }
}

/// Turns a configured binding into the key event it stands for, so tests never repeat the
/// binding list as data.
fn key_event(combo: &Combo) -> KeyEvent {
    let key = match combo.key {
        ComboKey::Text(c) => Key::Text(c.to_string()),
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

fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .expect("footer hints exist")
}

fn click(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("{key} exists"));
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }
}

#[test]
fn the_grid_computes_columns_from_the_width() {
    assert_eq!(grid::columns(1040.0), 4);
    assert_eq!(grid::columns(500.0), 1);
    assert!(grid::columns(1300.0) > 4);
    assert_eq!(grid::columns(1300.0), 5);
}

#[test]
fn the_grid_renders_one_cell_per_item() {
    let runtime = runtime(state_with(vec![
        item("a", "Cat"),
        item("b", "Dog"),
        item("c", "Fox"),
    ]));

    assert!(runtime.find("grid").is_some());
    for key in ["cell-a", "cell-b", "cell-c"] {
        assert!(runtime.find(key).is_some(), "{key} rendered");
    }
    let [_, _, width, height] = runtime.presented("cell-a").unwrap().0;
    assert_eq!((width, height), (grid::CELL_WIDTH, grid::CELL_HEIGHT));
}

#[test]
fn selection_moves_with_the_configured_bindings_and_clamps() {
    let items = ["a", "b", "c", "d", "e", "f"]
        .into_iter()
        .map(|id| item(id, id))
        .collect();
    let mut runtime = runtime(state_with(items));
    let columns = grid::columns(runtime.state.grid_width);
    let bindings = runtime.state.config.keybinds.clone();

    for combo in bindings.get(Action::MoveRight) {
        click(&mut runtime, "cell-a");
        press(&mut runtime, key_event(combo));
        assert_eq!(runtime.state.selected, 1, "{} moves right", combo.render());
    }

    for combo in bindings.get(Action::MoveLeft) {
        click(&mut runtime, "cell-b");
        press(&mut runtime, key_event(combo));
        assert_eq!(runtime.state.selected, 0, "{} moves left", combo.render());
    }

    for combo in bindings.get(Action::MoveDown) {
        click(&mut runtime, "cell-a");
        press(&mut runtime, key_event(combo));
        assert_eq!(
            runtime.state.selected,
            columns.min(5),
            "{} moves down a row",
            combo.render()
        );
    }

    for combo in bindings.get(Action::MoveUp) {
        click(&mut runtime, "cell-e");
        press(&mut runtime, key_event(combo));
        assert_eq!(
            runtime.state.selected,
            4usize.saturating_sub(columns),
            "{} moves up a row",
            combo.render()
        );
    }

    for combo in bindings.get(Action::MoveRight) {
        click(&mut runtime, "cell-f");
        press(&mut runtime, key_event(combo));
        assert_eq!(
            runtime.state.selected,
            5,
            "{} clamps at the end",
            combo.render()
        );
    }

    for combo in bindings.get(Action::MoveLeft) {
        click(&mut runtime, "cell-a");
        press(&mut runtime, key_event(combo));
        assert_eq!(
            runtime.state.selected,
            0,
            "{} clamps at the start",
            combo.render()
        );
    }
}

#[test]
fn movement_never_hijacks_typing_in_the_search_field() {
    let mut runtime = runtime(state_with(vec![
        item("a", "Lion"),
        item("b", "Lima"),
        item("c", "Lily"),
    ]));
    click(&mut runtime, "cell-b");
    assert_eq!(runtime.state.selected, 1);

    click(&mut runtime, "search");
    key(&mut runtime, Key::Text("l".into()), Mods::default());

    assert_eq!(runtime.state.query.text, "l");
    assert_eq!(runtime.state.selected, 1, "typing l did not move right");
}

#[test]
fn typing_filters_the_library_case_insensitively_and_clamps_selection() {
    let mut state = state_with(vec![
        item("a", "Happy Cat"),
        item("b", "Dog"),
        item("c", "Grumpy CAT video"),
    ]);
    state.selected = 2;
    let mut runtime = runtime(state);

    click(&mut runtime, "search");
    key(&mut runtime, Key::Text("cat".into()), Mods::default());

    assert!(runtime.find("cell-a").is_some());
    assert!(runtime.find("cell-c").is_some());
    assert!(
        runtime.find("cell-b").is_none(),
        "non-matching item filtered"
    );
    assert_eq!(
        runtime.state.selected, 1,
        "selection clamped to the filtered list"
    );

    runtime.update(|state, _| state.query = TextEdit::new(""));
    runtime.frame(0.0);
    runtime.frame(0.0);
    assert!(
        runtime.find("cell-b").is_some(),
        "clearing restores the list"
    );
}

#[test]
fn filtering_never_calls_the_source() {
    let fake = Rc::new(FakeSource::default());
    let source: Rc<dyn GifSource> = fake.clone();
    let mut state = state_with(vec![item("a", "Cat"), item("b", "Dog")]);
    state.source = source;
    let mut runtime = runtime(state);

    click(&mut runtime, "search");
    key(&mut runtime, Key::Text("c".into()), Mods::default());

    assert!(fake.calls.borrow().is_empty());
}

#[test]
fn the_footer_renders_the_configured_bindings() {
    let mut state = state_with(vec![]);
    let mut keybinds = Keybinds::default();
    keybinds.set(Action::Copy, vec![Combo::parse("ctrl+c").unwrap()]);
    let configured = format!("[{}]", keybinds.get(Action::Copy)[0].render());
    state.config.keybinds = keybinds;
    let runtime = runtime(state);

    let hints = footer_text(&runtime);
    let parts: Vec<&str> = hints.split("  ·  ").collect();
    let copy_hints: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| part.starts_with(&configured))
        .collect();
    assert_eq!(
        copy_hints.len(),
        1,
        "only the configured copy hint is shown: {hints:?}"
    );
    let default = Keybinds::default().get(Action::Copy)[0].render();
    assert!(
        !hints.contains(&format!("[{default}]")),
        "the default copy binding is gone: {hints:?}"
    );
}

#[test]
fn the_footer_follows_a_rebind_of_every_action() {
    let mut keybinds = Keybinds::default();
    let mut expected = Vec::new();
    for (index, action) in Action::ALL.into_iter().enumerate() {
        let combo = Combo::parse(&format!("alt+{}", (b'a' + index as u8) as char)).unwrap();
        expected.push(combo.render());
        keybinds.set(action, vec![combo]);
    }

    let mut state = state_with(vec![item("a", "Cat")]);
    state.config.keybinds = keybinds.clone();
    let home = runtime(state);
    let hints = footer_text(&home);
    for combo in &expected {
        assert!(
            hints.contains(&format!("[{combo}]")),
            "{combo} follows the config: {hints:?}"
        );
    }

    let mut state = state_with(vec![]);
    state.config.keybinds = keybinds;
    state.open_import();
    let import = runtime(state);
    let hints = footer_text(&import);
    assert_eq!(
        hints.matches('[').count(),
        1,
        "the import footer lists only quit: {hints:?}"
    );
    let quit = import.state.config.keybinds.get(Action::Quit)[0].render();
    assert!(hints.contains(&format!("[{quit}]")), "{hints:?}");
}

#[test]
fn the_home_footer_brackets_every_binding() {
    let runtime = runtime(state_with(vec![item("a", "Cat")]));
    let hints = footer_text(&runtime);
    let keybinds = &runtime.state.config.keybinds;

    for action in [
        Action::MoveLeft,
        Action::MoveRight,
        Action::MoveUp,
        Action::MoveDown,
        Action::Copy,
        Action::CopyOnce,
        Action::CopyImage,
        Action::CopyImageOnce,
        Action::Delete,
        Action::Import,
        Action::FocusSearch,
        Action::Quit,
    ] {
        let combo = keybinds.get(action)[0].render();
        assert!(
            hints.contains(&format!("[{combo}]")),
            "{} is bracketed in the footer: {hints:?}",
            action.name()
        );
    }
    assert_eq!(
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("footer-hints"))
            .and_then(|element| element.text_color),
        Some(runtime.state.config.colors.muted),
        "descriptions are muted"
    );
}

#[test]
fn the_focus_search_binding_focuses_the_search_field_from_the_grid() {
    let mut runtime = runtime(state_with(vec![item("a", "Cat")]));
    click(&mut runtime, "cell-a");
    assert_eq!(runtime.presented_focus_key(), Some("cell-a"));

    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    press(&mut runtime, key_event(&combo));

    assert_eq!(
        runtime.presented_focus_key(),
        Some("search"),
        "{} focuses the search field",
        combo.render()
    );
}

#[test]
fn hovering_a_pressable_control_shows_the_pointer_cursor() {
    let mut runtime = runtime(state_with(vec![item("a", "Cat")]));

    let (x, y) = runtime.find("cell-a").unwrap();
    runtime.pointer_move(x, y);

    assert_eq!(runtime.cursor(), Cursor::Pointer);
}

#[test]
fn a_status_message_replaces_the_hints_then_returns() {
    let mut runtime = runtime(state_with(vec![]));
    runtime.update(|state, _| {
        state.status = Some("GIF copied".to_string());
        state.status_until = 0.25;
    });
    runtime.frame(0.0);

    assert_eq!(footer_text(&runtime), "GIF copied");

    for _ in 0..20 {
        runtime.frame(1.0 / 60.0);
    }

    let hints = footer_text(&runtime);
    assert_eq!(
        hints,
        footer::hints(&runtime.state.config.keybinds, footer::Screen::Home),
        "hints returned"
    );
    assert!(!hints.contains("GIF copied"));
}

#[test]
fn escape_in_the_search_field_keeps_the_filter_and_returns_focus_to_the_grid() {
    let mut runtime = runtime(state_with(vec![item("a", "Cat"), item("b", "Dog")]));
    click(&mut runtime, "search");
    key(&mut runtime, Key::Text("cat".into()), Mods::default());
    assert_eq!(runtime.state.query.text, "cat");

    key(&mut runtime, Key::Escape, Mods::default());

    assert_eq!(runtime.state.mode, Mode::Home);
    assert_eq!(
        runtime.state.query.text, "cat",
        "Escape keeps the filter text"
    );
    assert!(runtime.find("cell-a").is_some());
    assert!(runtime.find("cell-b").is_none(), "the filter stays applied");
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("cell-a"),
        "Escape returns focus to the grid"
    );
    assert!(
        !runtime.state.quit_requested,
        "Escape in the field does not quit"
    );
}

#[test]
fn the_selected_cell_gets_the_accent_border() {
    let mut state = state_with(vec![item("a", "Cat"), item("b", "Dog")]);
    state.selected = 1;
    let runtime = runtime(state);
    let accent = runtime.state.config.colors.accent;

    let selected = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("cell-b"))
        .expect("selected cell");
    let other = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("cell-a"))
        .expect("other cell");

    assert_eq!(selected.border_color, Some(accent));
    assert_eq!(other.border_color, None);
}

#[test]
fn escape_on_the_grid_requests_quit() {
    let mut runtime = runtime(state_with(vec![item("a", "Cat")]));
    click(&mut runtime, "cell-a");

    key(&mut runtime, Key::Escape, Mods::default());

    assert!(runtime.state.quit_requested);
}

#[test]
fn the_home_screen_shows_empty_hints_when_the_library_is_empty() {
    let runtime = runtime(state_with(vec![]));

    assert!(runtime.find("grid").is_some());
    assert!(runtime.find("search").is_some());
    assert!(footer_text(&runtime).contains('['));
}
