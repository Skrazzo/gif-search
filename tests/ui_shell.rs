//! App shell: grid maths, selection, filtering and the footer.

mod common;

use std::rc::Rc;

use common::{QuerySource, click, element, footer_text, key_event, rect};
use gif_search::app::{self, AppState, Mode, view};
use gif_search::config::DEFAULT_GRID_MIN_SIDE;
use gif_search::keybinds::{
    Action, Combo, ComboKey, Keybinds, SETTINGS_SHORTCUT, SHORTCUTS_SHORTCUT,
};
use gif_search::klipy::{GifResult, GifSource};
use gif_search::ui::{footer, grid, media};
use rune::{Cursor, Env, Key, KeyEvent, Mods, Runtime, TextEdit};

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

/// Resizes the window and settles the layout feedback (`grid_width`) and the cell springs.
fn resize(runtime: &mut Runtime<AppState>, width: f32) {
    runtime.set_viewport((width, app::WINDOW_SIZE.1), 2.0);
    runtime.update(|_, tx| tx.instant());
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }
}

fn items(count: usize) -> Vec<GifResult> {
    (0..count)
        .map(|index| item(&format!("i{index}"), &format!("Item {index}")))
        .collect()
}

#[test]
fn cells_are_8_apart_with_media_4_inside_an_8_rounded_box() {
    let mut runtime = runtime(state_with(items(6)));
    resize(&mut runtime, app::WINDOW_SIZE.0);
    let columns = grid::columns(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
    let first = rect(&runtime, "box-cell-i0");
    let next = rect(&runtime, "box-cell-i1");
    let cell = rect(&runtime, "cell-i0");
    let below = rect(&runtime, &format!("box-cell-i{columns}"));

    assert_eq!(next[0] - (first[0] + first[2]), 8.0, "8 between columns");
    assert_eq!(
        below[1] - (cell[1] + cell[3]),
        8.0,
        "8 from a caption to the next row"
    );
    assert_eq!(element(&runtime, "box-cell-i0").radius, 8.0);
    assert_eq!(grid::BOX_PADDING, 4.0, "the media sits 4 inside the box");
}

#[test]
fn the_default_window_shows_five_columns() {
    assert_eq!(grid::columns(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE), 5);
    assert_eq!(
        grid::columns(app::WINDOW_SIZE.0 - 256.0, DEFAULT_GRID_MIN_SIDE),
        3
    );
}

#[test]
fn configured_thumbnail_size_changes_layout_and_keyboard_movement() {
    let (_dir, path) = common::config_file("grid_min_side = 250\n");
    let mut state = state_with(items(6));
    state.config = gif_search::config::Config::load_with_env(&path, &common::no_env).unwrap();
    let mut runtime = runtime(state);
    resize(&mut runtime, app::WINDOW_SIZE.0);
    let first = rect(&runtime, "box-cell-i0");
    let last = rect(&runtime, "box-cell-i3");
    let next_row = rect(&runtime, "box-cell-i4");
    assert_eq!(last[1], first[1]);
    assert_eq!(next_row[0], first[0]);
    assert!(next_row[1] > first[1]);

    click(&mut runtime, "cell-i0");
    key(&mut runtime, Key::Down, Mods::default());
    assert_eq!(runtime.state.selected, 4);
}

#[test]
fn a_column_is_added_exactly_when_one_more_minimum_cell_fits() {
    for columns in 1..8 {
        let fits = 2.0 * grid::INSET
            + columns as f32 * DEFAULT_GRID_MIN_SIDE as f32
            + (columns - 1) as f32 * grid::GUTTER;
        assert_eq!(grid::columns(fits, DEFAULT_GRID_MIN_SIDE), columns);
        assert_eq!(
            grid::columns(fits - 1.0, DEFAULT_GRID_MIN_SIDE),
            (columns - 1).max(1)
        );
    }
}

#[test]
fn square_cells_stretch_to_fill_the_row_between_the_insets() {
    let mut runtime = runtime(state_with(items(10)));
    for width in [app::WINDOW_SIZE.0, app::WINDOW_SIZE.0 + 200.0] {
        resize(&mut runtime, width);
        let columns = grid::columns(width, DEFAULT_GRID_MIN_SIDE);
        let first = rect(&runtime, "box-cell-i0");
        let last = rect(&runtime, &format!("box-cell-i{}", columns - 1));
        let below = rect(&runtime, &format!("box-cell-i{columns}"));

        assert_eq!(first[2], first[3], "{width}: the box is square");
        assert!(
            (first[0] - grid::INSET).abs() < 0.5,
            "{width}: left edge {first:?}"
        );
        assert!(
            (last[0] + last[2] - (width - grid::INSET)).abs() < 0.5,
            "{width}: the row ends at the right inset: {last:?}"
        );
        assert!(
            (below[0] - first[0]).abs() < 0.5,
            "{width}: {columns} columns, then the next row"
        );
    }
    let narrow = grid::side(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
    let wide = grid::side(app::WINDOW_SIZE.0 + 200.0, DEFAULT_GRID_MIN_SIDE);
    assert_eq!(
        grid::columns(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        grid::columns(app::WINDOW_SIZE.0 + 200.0, DEFAULT_GRID_MIN_SIDE),
        "the setup keeps the column count"
    );
    assert!(
        wide > narrow,
        "widening grows every cell: {narrow} -> {wide}"
    );
}

#[test]
fn rows_are_spaced_by_the_width_dependent_row_height() {
    let mut runtime = runtime(state_with(items(12)));
    for width in [app::WINDOW_SIZE.0, app::WINDOW_SIZE.0 + 200.0] {
        resize(&mut runtime, width);
        let columns = grid::columns(width, DEFAULT_GRID_MIN_SIDE);
        let first = rect(&runtime, "box-cell-i0");
        let below = rect(&runtime, &format!("box-cell-i{columns}"));
        assert!(
            (below[1]
                - first[1]
                - media::row_height(runtime.state.grid_width, runtime.state.config.grid_min_side))
            .abs()
                < 0.5,
            "{width}: rows {first:?} and {below:?}"
        );
    }
}

#[test]
fn the_grid_starts_below_the_divider_and_lines_up_with_the_search_text() {
    let runtime = runtime(state_with(items(2)));
    let divider = rect(&runtime, "header-divider");
    let first = rect(&runtime, "box-cell-i0");
    let search = element(&runtime, "search");

    assert!(
        (first[1] - (divider[1] + divider[3] + grid::TOP)).abs() < 0.5,
        "the first row starts {} below the divider: {first:?} vs {divider:?}",
        grid::TOP
    );
    assert!(
        (search.rect[0] + search.inset[0] - grid::INSET).abs() < 0.5,
        "the search text starts at the inset: {:?} {:?}",
        search.rect,
        search.inset
    );
    assert!((first[0] - grid::INSET).abs() < 0.5);
    let [border_x, _, border_width, border_height] = rect(&runtime, "footer-border");
    assert_eq!(
        [border_x, border_width, border_height],
        [0.0, app::WINDOW_SIZE.0, 1.0]
    );
    let hints = element(&runtime, "footer-hints");
    let [x, _, width, _] = rect(&runtime, "footer-shortcuts");
    assert!((hints.rect[0] + hints.inset[0] - grid::INSET).abs() < 0.5);
    assert!((x + width - (app::WINDOW_SIZE.0 - grid::INSET)).abs() < 0.5);
}

#[test]
fn the_macos_titlebar_adds_no_gap_above_the_search() {
    let mut runtime = Runtime::new(
        state_with(vec![item("a", "A")]),
        view,
        app::WINDOW_SIZE,
        Env::new(true, 2.0),
    );
    runtime.set_chrome_insets(rune::ChromeInsets::default().with_top(28.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(0.0);

    assert!(runtime.find("titlebar-drag").is_none());
    assert_eq!(
        rect(&runtime, "search")[1],
        8.0,
        "the search keeps the header's original 8 pt top padding"
    );
}

#[test]
fn the_search_box_has_no_fill_or_border_and_a_divider_spans_the_window() {
    let runtime = runtime(state_with(vec![]));
    let search = element(&runtime, "search");
    assert_eq!(search.fill.a, 0.0, "no fill: {:?}", search.fill);
    assert_eq!(search.border_color, None, "no border");

    let divider = element(&runtime, "header-divider");
    assert_eq!(divider.fill, runtime.state.config.colors.border);
    assert_eq!(divider.rect[3], 1.0);
    assert_eq!(
        (divider.rect[0], divider.rect[2]),
        (0.0, app::WINDOW_SIZE.0)
    );
    let header = rect(&runtime, "header");
    assert!(
        (divider.rect[1] - (header[1] + header[3])).abs() < 0.5,
        "the divider sits under the header"
    );
}

#[test]
fn the_caption_sits_under_the_box_with_the_name_left_and_the_size_right() {
    let mut sized = item(
        "a",
        "A long name that will not fit inside one cell caption line",
    );
    sized.copy.size = Some(421_888);
    let runtime = runtime(state_with(vec![sized.clone(), item("b", "No size")]));
    let media_box = rect(&runtime, "box-cell-a");
    let name = element(&runtime, "name-cell-a");
    let size = element(&runtime, "size-cell-a");

    assert_eq!(name.text.as_deref(), Some(sized.title.as_str()));
    assert_eq!(size.text, Some(grid::file_size(421_888)));
    assert_eq!(size.text_color, Some(runtime.state.config.colors.muted));
    for part in [&name, &size] {
        assert!(
            part.rect[1] >= media_box[1] + media_box[3],
            "the caption is below the box: {:?} vs {media_box:?}",
            part.rect
        );
    }
    assert!(
        (name.rect[0] - media_box[0]).abs() < 0.5,
        "the name starts at the left"
    );
    assert!(
        (size.rect[0] + size.rect[2] - (media_box[0] + media_box[2])).abs() < 0.5,
        "the size ends at the right"
    );
    assert!(
        name.rect[0] + name.rect[2] <= size.rect[0],
        "the long name is truncated before the size"
    );
    assert!(
        runtime.find("size-cell-b").is_none(),
        "no size text when none was reported"
    );
}

#[test]
fn the_back_button_shows_only_in_search_mode_left_of_the_search_box() {
    let home = runtime(state_with(vec![item("a", "Cat")]));
    assert!(
        home.find("back").is_none(),
        "no back button on the home screen"
    );

    let mut state = state_with(vec![item("r", "Result")]);
    state.mode = Mode::Search;
    state.query = TextEdit::new("cats");
    state.search_query = "cats".to_string();
    let search = runtime(state);
    let back = rect(&search, "back");
    let field = rect(&search, "search");
    assert!(back[0] + back[2] <= field[0], "left of the search box");
    let centre = |r: [f32; 4]| r[1] + r[3] / 2.0;
    assert!((centre(back) - centre(field)).abs() < 1.0, "same row");
    let search_field = element(&search, "search");
    let arrow = search
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some("←"))
        .expect("the back arrow");
    assert_eq!(
        arrow.rect[1],
        search_field.rect[1] + search_field.inset[1],
        "the arrow's line box starts with the search text's, so they share a baseline"
    );
}

#[test]
fn the_back_button_does_what_escape_does_on_the_search_grid() {
    let seed = || {
        let mut state = state_with(vec![item("r", "Result")]);
        state.mode = Mode::Search;
        state.query = TextEdit::new("cats");
        state.search_query = "cats".to_string();
        state.has_next = true;
        runtime(state)
    };

    let mut by_escape = seed();
    click(&mut by_escape, "cell-r");
    key(&mut by_escape, Key::Escape, Mods::default());

    let mut by_back = seed();
    click(&mut by_back, "back");

    for runtime in [&by_escape, &by_back] {
        assert_eq!(runtime.state.mode, Mode::Home);
        assert_eq!(runtime.state.query.text, "");
        assert!(!runtime.state.quit_requested);
    }
    assert!(
        by_back.find("cell-r").is_none(),
        "the search results are gone"
    );
    assert_eq!(by_back.state.items, by_escape.state.items);
    assert_eq!(by_back.state.search_query, by_escape.state.search_query);
    assert_eq!(by_back.state.has_next, by_escape.state.has_next);
    assert_eq!(
        by_back.presented_focus_key(),
        by_escape.presented_focus_key()
    );
    assert!(
        by_back.find("back").is_none(),
        "the home screen hides it again"
    );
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
    let cell = rect(&runtime, "box-cell-a");
    let side = grid::side(runtime.state.grid_width, runtime.state.config.grid_min_side);
    common::assert_square_size(cell, side);
}

#[test]
fn selection_moves_with_the_configured_bindings_and_clamps() {
    let items = ["a", "b", "c", "d", "e", "f"]
        .into_iter()
        .map(|id| item(id, id))
        .collect();
    let mut runtime = runtime(state_with(items));
    let columns = grid::columns(runtime.state.grid_width, runtime.state.config.grid_min_side);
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
    let fake = Rc::new(QuerySource::default());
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
fn the_shortcuts_panel_lists_every_rebound_action() {
    let mut keybinds = Keybinds::default();
    let mut expected = Vec::new();
    for (index, action) in Action::ALL.into_iter().enumerate() {
        let letter = (b'a' + index as u8) as char;
        let combos = [
            Combo::parse(&format!("alt+{letter}")).unwrap(),
            Combo::parse(&format!("ctrl+alt+{letter}")).unwrap(),
        ];
        let label = match action {
            Action::Quit => "quit / back".to_owned(),
            Action::Delete => "delete / remove".to_owned(),
            _ => action.name().replace('_', " "),
        };
        expected.push((
            label,
            format!("{} / {}", combos[0].render(), combos[1].render()),
        ));
        keybinds.set(action, combos.to_vec());
    }
    expected.extend([
        ("settings".to_owned(), SETTINGS_SHORTCUT.render()),
        ("shortcuts".to_owned(), SHORTCUTS_SHORTCUT.render()),
    ]);

    let mut state = state_with(vec![item("a", "Cat")]);
    state.config.keybinds = keybinds.clone();
    let mut home = runtime(state);
    click(&mut home, "footer-shortcuts");
    let panel = home.elements();
    for (label, keys) in &expected {
        let labels: Vec<_> = panel
            .iter()
            .filter(|el| el.text.as_ref() == Some(label))
            .collect();
        assert_eq!(labels.len(), 1, "one row labeled {label}");
        let siblings: Vec<_> = panel
            .iter()
            .filter(|el| el.parent == labels[0].parent && el.text.as_ref() == Some(keys))
            .collect();
        assert_eq!(siblings.len(), 1, "{label} shows {keys}");
    }

    let mut state = state_with(vec![]);
    state.config.keybinds = keybinds;
    state.open_import();
    let import = runtime(state);
    let hints = footer_text(&import);
    let keybinds = &import.state.config.keybinds;
    let applies = [
        Action::MoveLeft,
        Action::MoveDown,
        Action::MoveUp,
        Action::MoveRight,
        Action::Delete,
        Action::Quit,
    ];
    assert_eq!(
        hints.matches('[').count(),
        applies.len() + 1,
        "the import footer lists move, remove, back, and settings: {hints:?}"
    );
    for action in applies {
        let combo = keybinds.get(action)[0].render();
        assert!(
            hints.contains(&format!("[{combo}]")),
            "{} follows the config on the import screen: {hints:?}",
            action.name()
        );
    }
}

#[test]
fn the_home_footer_brackets_frequent_bindings() {
    let runtime = runtime(state_with(vec![item("a", "Cat")]));
    let hints = footer_text(&runtime);
    let keybinds = &runtime.state.config.keybinds;

    for action in [
        Action::MoveLeft,
        Action::MoveRight,
        Action::MoveUp,
        Action::MoveDown,
        Action::Copy,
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

    let selected = element(&runtime, "ring-cell-b");
    let other = element(&runtime, "box-cell-a");

    assert_eq!(selected.border_color, Some(accent));
    assert_eq!(other.border_color, None);
    assert!(
        runtime.find("ring-cell-a").is_none(),
        "no ring when unselected"
    );

    // The ring sits just outside the box, so it never covers the 4 px padding round the media.
    let media_box = rect(&runtime, "box-cell-b");
    let ring = rect(&runtime, "ring-cell-b");
    assert_eq!(
        ring,
        [
            media_box[0] - grid::RING,
            media_box[1] - grid::RING,
            media_box[2] + 2.0 * grid::RING,
            media_box[3] + 2.0 * grid::RING
        ],
        "the ring wraps the box from outside"
    );
    assert_eq!(
        element(&runtime, "cell-b").border_color,
        None,
        "the caption is outside the border"
    );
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

fn rebind(state: &mut AppState, action: Action, combo: &str) {
    state
        .config
        .keybinds
        .set(action, vec![Combo::parse(combo).unwrap()]);
}

#[test]
fn a_rebound_quit_quits_from_home_and_escape_no_longer_does() {
    let mut state = state_with(vec![item("a", "Cat")]);
    rebind(&mut state, Action::Quit, "q");
    let mut runtime = runtime(state);
    click(&mut runtime, "cell-a");

    key(&mut runtime, Key::Escape, Mods::default());
    assert!(!runtime.state.quit_requested, "Escape is no longer quit");

    key(&mut runtime, Key::Text("q".into()), Mods::default());
    assert!(runtime.state.quit_requested, "the rebound quit quits");
}

#[test]
fn a_rebound_quit_key_types_into_the_search_field() {
    let mut state = state_with(vec![item("a", "Cat")]);
    rebind(&mut state, Action::Quit, "q");
    let mut runtime = runtime(state);
    click(&mut runtime, "search");

    key(&mut runtime, Key::Text("q".into()), Mods::default());

    assert_eq!(runtime.state.query.text, "q");
    assert!(!runtime.state.quit_requested);
}

#[test]
fn escape_bound_to_another_action_runs_that_action() {
    let mut state = state_with(vec![item("a", "Cat")]);
    rebind(&mut state, Action::Quit, "q");
    rebind(&mut state, Action::FocusSearch, "esc");
    let mut runtime = runtime(state);
    click(&mut runtime, "cell-a");

    key(&mut runtime, Key::Escape, Mods::default());

    assert_eq!(runtime.presented_focus_key().as_deref(), Some("search"));
    assert!(!runtime.state.quit_requested);
}

#[test]
fn the_focus_search_binding_focuses_the_search_field_in_an_empty_library() {
    let mut runtime = runtime(state_with(Vec::new()));
    assert_eq!(runtime.presented_focus_key(), Some("grid"));

    let combo = runtime.state.config.keybinds.get(Action::FocusSearch)[0].clone();
    press(&mut runtime, key_event(&combo));

    assert_eq!(runtime.presented_focus_key(), Some("search"));
}

#[test]
fn arrow_keys_in_the_search_field_never_move_the_selection() {
    let mut runtime = runtime(state_with(items(3)));
    let bindings = runtime.state.config.keybinds.clone();
    let arrows: Vec<Combo> = [
        Action::MoveLeft,
        Action::MoveRight,
        Action::MoveUp,
        Action::MoveDown,
    ]
    .into_iter()
    .flat_map(|action| bindings.get(action).to_vec())
    .filter(|combo| {
        matches!(
            combo.key,
            ComboKey::Left | ComboKey::Right | ComboKey::Up | ComboKey::Down
        )
    })
    .collect();
    assert_eq!(arrows.len(), 4, "every direction has an arrow binding");
    click(&mut runtime, "cell-i1");
    click(&mut runtime, "search");

    for combo in arrows {
        press(&mut runtime, key_event(&combo));
        assert_eq!(runtime.state.selected, 1, "{} moved", combo.render());
        assert_eq!(runtime.presented_focus_key(), Some("search"));
    }
}

/// Moves the selection down six rows and checks the selected box is inside the grid viewport.
fn assert_selection_scrolls_into_view(mut runtime: Runtime<AppState>) {
    let first = grid::cell_key(&runtime.state.items[0]);
    click(&mut runtime, &first);
    let down = runtime.state.config.keybinds.get(Action::MoveDown)[0].clone();
    for _ in 0..6 {
        press(&mut runtime, key_event(&down));
    }
    for _ in 0..20 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(
        runtime.state.selected,
        6 * grid::columns(runtime.state.grid_width, runtime.state.config.grid_min_side)
    );
    let selected = runtime.state.visible_items()[runtime.state.selected].clone();
    let cell = rect(&runtime, &grid::box_key(&selected));
    let viewport = rect(&runtime, "grid");
    assert!(runtime.state.scroll_y > 0.0, "the grid scrolled");
    assert!(
        cell[1] >= viewport[1] - 0.5 && cell[1] + cell[3] <= viewport[1] + viewport[3] + 0.5,
        "the selected box is inside the viewport: {cell:?} in {viewport:?}"
    );
}

#[test]
fn the_home_selection_stays_scrolled_into_view() {
    assert_selection_scrolls_into_view(runtime(state_with(items(40))));
}

#[test]
fn the_search_selection_stays_scrolled_into_view() {
    assert_selection_scrolls_into_view(runtime(AppState {
        mode: Mode::Search,
        query: TextEdit::new("cats"),
        search_query: "cats".to_string(),
        ..state_with(items(40))
    }));
}

#[test]
fn selecting_a_cell_keeps_every_box_size_and_position() {
    let mut runtime = runtime(state_with(items(6)));
    resize(&mut runtime, app::WINDOW_SIZE.0);
    let boxes = |runtime: &Runtime<AppState>| -> Vec<[f32; 4]> {
        runtime
            .state
            .items
            .iter()
            .map(|item| rect(runtime, &grid::box_key(item)))
            .collect()
    };
    let before = boxes(&runtime);
    assert_eq!(runtime.state.selected, 0);

    let right = runtime.state.config.keybinds.get(Action::MoveRight)[0].clone();
    press(&mut runtime, key_event(&right));
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(runtime.state.selected, 1);
    assert_eq!(boxes(&runtime), before);
}
#[test]
fn fractional_cell_widths_keep_grid_rows_and_keyboard_movement_in_sync() {
    let mut state = state_with(items(14));
    state.config.grid_min_side = 51;
    let mut runtime = runtime(state);
    resize(&mut runtime, 800.0);

    let first = rect(&runtime, "box-cell-i0");
    let last = rect(&runtime, "box-cell-i12");
    let next = rect(&runtime, "box-cell-i13");
    assert!((first[1] - last[1]).abs() < 0.5);
    assert!((first[0] - next[0]).abs() < 0.5);

    click(&mut runtime, "cell-i0");
    key(&mut runtime, Key::Down, Mods::default());
    assert_eq!(runtime.state.selected, 13);
}
