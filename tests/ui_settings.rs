mod common;

use gif_search::app::AppState;
use gif_search::config::Config;
use gif_search::keybinds::SHORTCUTS_SHORTCUT;
use rune::{Key, KeyEvent, Mods, Runtime};

fn open(runtime: &mut Runtime<AppState>) {
    runtime.key(KeyEvent {
        key: Key::Text(",".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    common::advance(runtime, 3);
    assert!(runtime.find("settings-card").is_some());
}

#[test]
fn settings_shortcut_opens_from_search_and_escape_restores_focus() {
    let mut runtime = common::render(AppState::default());
    let shortcut = gif_search::keybinds::Combo::parse("ctrl+,").unwrap();
    assert!(common::footer_text(&runtime).contains(&format!("[{}] settings", shortcut.render())));
    common::click(&mut runtime, "search");
    open(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 3);
    assert!(runtime.find("settings-card").is_none());
    assert_eq!(runtime.presented_focus_key().as_deref(), Some("search"));
}

#[test]
fn save_applies_size_and_persists_the_folder_selected_in_the_picker() {
    let (dir, path) =
        common::config_file("# user comment\ngrid_min_side = 250 # size note\ncustom = true\n");
    let folder = dir.path().join("GIF library");
    std::fs::create_dir(&folder).unwrap();
    let mut runtime = common::render(AppState {
        config: Config::load_with_env(&path, &common::no_env).unwrap(),
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Text("175".into()),
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 2);
    common::click(&mut runtime, "settings-browse");
    assert!(matches!(
        runtime.file_dialog(),
        Some((rune::FileDialogKind::Folder, _))
    ));
    runtime.resolve_file_dialog(Some(folder.clone())).unwrap();
    common::advance(&mut runtime, 2);
    common::click(&mut runtime, "settings-save");

    assert!(runtime.find("settings-card").is_none());
    assert_eq!(runtime.state.config.grid_min_side, 175);
    let loaded = Config::load_with_env(&path, &common::no_env).unwrap();
    assert_eq!(loaded.grid_min_side, 175);
    assert_eq!(loaded.library_path.as_deref(), folder.to_str());
    assert!(
        runtime.state.library.is_none(),
        "library changes on restart"
    );
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(saved.contains("# user comment"));
    assert!(saved.contains("grid_min_side = 175 # size note"));
    assert!(saved.contains("custom = true"));
}

#[test]
fn save_applies_debounce_and_startup_focus_and_rejects_a_bad_debounce() {
    let (_dir, path) = common::config_file("focus_search_on_startup = false\ndebounce_ms = 1000\n");
    let mut runtime = common::render(AppState {
        config: Config::load_with_env(&path, &common::no_env).unwrap(),
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);
    assert!(runtime.find("settings-debounce").is_some());
    assert!(runtime.find("settings-focus-startup").is_some());

    // The checkbox reflects the file: one click toggles `false` to `true`.
    common::click(&mut runtime, "settings-focus-startup");
    // The debounce field takes typed text: focus it, select all, replace with 250.
    common::click(&mut runtime, "settings-debounce");
    runtime.update(|state, _| {
        let draft = state.settings.as_mut().unwrap();
        draft
            .debounce_ms
            .set_selection(0, draft.debounce_ms.text.len());
    });
    common::advance(&mut runtime, 1);
    runtime.key(KeyEvent {
        key: Key::Text("250".into()),
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 2);
    common::click(&mut runtime, "settings-save");

    assert!(runtime.find("settings-card").is_none());
    assert_eq!(runtime.state.config.debounce_ms, 250);
    assert!(runtime.state.config.focus_search_on_startup);
    let loaded = Config::load_with_env(&path, &common::no_env).unwrap();
    assert_eq!(loaded.debounce_ms, 250);
    assert!(loaded.focus_search_on_startup);

    // An invalid debounce keeps the form open with an error and writes nothing.
    open(&mut runtime);
    common::click(&mut runtime, "settings-debounce");
    runtime.update(|state, _| {
        let draft = state.settings.as_mut().unwrap();
        draft
            .debounce_ms
            .set_selection(0, draft.debounce_ms.text.len());
    });
    common::advance(&mut runtime, 1);
    runtime.key(KeyEvent {
        key: Key::Text("0".into()),
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 2);
    let before = std::fs::read_to_string(&path).unwrap();
    common::click(&mut runtime, "settings-save");
    assert!(runtime.find("settings-card").is_some());
    assert!(runtime.find("settings-error").is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert_eq!(runtime.state.config.debounce_ms, 250);
}

#[test]
fn settings_draft_reflects_the_config() {
    let (_dir, path) = common::config_file("focus_search_on_startup = true\ndebounce_ms = 250\n");
    let mut runtime = common::render(AppState {
        config: Config::load_with_env(&path, &common::no_env).unwrap(),
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);

    let draft = runtime.state.settings.as_ref().unwrap();
    assert!(
        draft.focus_search_on_startup,
        "the checkbox starts checked from the config"
    );
    assert_eq!(draft.debounce_ms.text, "250");
    common::click(&mut runtime, "settings-cancel");
    assert!(runtime.find("settings-card").is_none());
    // Cancelling writes nothing.
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("debounce_ms = 250")
    );
}

#[test]
fn open_config_folder_opens_the_config_parent_and_keeps_settings_open() {
    let (_dir, path) = common::config_file("# keep this comment\n");
    let mut runtime = common::render(AppState {
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);
    common::click(&mut runtime, "settings-open-config");

    assert_eq!(
        runtime.take_path_requests(),
        vec![rune::PathRequest {
            path: path.parent().unwrap().to_path_buf(),
            action: rune::PathAction::Open,
        }]
    );
    assert!(runtime.find("settings-card").is_some());
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "# keep this comment\n"
    );
}

#[test]
fn invalid_folder_keeps_the_draft_open_and_cancel_discards_it() {
    let (_dir, path) = common::config_file("library_path = \"/before\"\n");
    let mut runtime = common::render(AppState {
        config: Config::load_with_env(&path, &common::no_env).unwrap(),
        config_path: path.clone(),
        ..AppState::default()
    });
    let before = std::fs::read_to_string(&path).unwrap();
    open(&mut runtime);
    common::click(&mut runtime, "settings-browse");
    runtime
        .resolve_file_dialog(Some("relative-folder".into()))
        .unwrap();
    common::advance(&mut runtime, 2);
    common::click(&mut runtime, "settings-save");
    assert!(runtime.find("settings-error").is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    common::click(&mut runtime, "settings-cancel");
    assert!(runtime.find("settings-card").is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn shift_enter_saves_the_single_line_thumbnail_size() {
    let (_dir, path) = common::config_file("");
    let mut runtime = common::render(AppState {
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Text("175".into()),
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 2);
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    common::advance(&mut runtime, 4);
    assert!(runtime.find("settings-card").is_none());
    assert_eq!(
        Config::load_with_env(&path, &common::no_env)
            .unwrap()
            .grid_min_side,
        175
    );
}

#[test]
fn shortcuts_opens_above_its_undimmed_hint_and_dismisses() {
    let mut runtime = common::render(AppState::default());
    common::click(&mut runtime, "search");
    let keys = KeyEvent {
        key: Key::Command('/'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    };
    runtime.key(keys.clone());
    common::advance(&mut runtime, 4);
    let [x, y, width, height] = common::rect(&runtime, "shortcuts-card");
    let [hint_x, hint_y, hint_width, _] = common::rect(&runtime, "footer-shortcuts");
    assert!(runtime.find("shortcuts-close").is_none());
    assert!((x + width - hint_x - hint_width).abs() < 0.5);
    assert!(y + height < hint_y);
    assert!(runtime.find("modal-backdrop").is_none());
    let hint = format!("[{}] shortcuts", SHORTCUTS_SHORTCUT.render());
    let hint = runtime
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some(hint.as_str()))
        .expect("footer shortcut text");
    assert_eq!((hint.opacity, hint.layer_opacity), (1.0, 1.0));
    assert_eq!(hint.text_color, Some(runtime.state.config.colors.muted));

    runtime.key(keys);
    common::advance(&mut runtime, 4);
    assert!(runtime.find("shortcuts-card").is_none());
    assert_eq!(runtime.presented_focus_key().as_deref(), Some("search"));

    common::click(&mut runtime, "footer-shortcuts");
    assert!(runtime.find("shortcuts-card").is_some());
    common::click(&mut runtime, "search");
    assert!(runtime.find("shortcuts-card").is_none());

    common::click(&mut runtime, "footer-shortcuts");
    assert!(runtime.find("shortcuts-card").is_some());
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    common::advance(&mut runtime, 4);
    assert!(runtime.find("shortcuts-card").is_none());
    assert!(!runtime.state.quit_requested);
}

#[test]
fn shortcuts_fits_above_the_footer_and_scrolls_in_a_short_window() {
    let mut runtime = common::render(AppState::default());
    runtime.set_viewport((420.0, 270.0), 2.0);
    common::advance(&mut runtime, 60);
    runtime.key(common::key_event(&SHORTCUTS_SHORTCUT));
    common::advance(&mut runtime, 60);
    let [x, y, width, height] = common::rect(&runtime, "shortcuts-card");
    let [_, hint_y, _, _] = common::rect(&runtime, "footer-shortcuts");
    assert!(y > 0.0 && y + height < hint_y);
    let last_row = |runtime: &Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .find(|el| el.text.as_deref() == Some("shortcuts"))
            .expect("last shortcut label")
    };
    assert_eq!(last_row(&runtime).visible[3], 0.0);
    runtime.wheel(x + width / 2.0, y + height / 2.0, -650.0);
    common::advance(&mut runtime, 40);
    let last = last_row(&runtime);
    assert_eq!(last.visible[3], last.rect[3]);
}

#[test]
fn unchecked_settings_checkbox_has_a_visible_outline() {
    let mut runtime = common::render(AppState::default());
    open(&mut runtime);
    let node = common::element(&runtime, "settings-focus-startup-box");
    assert_eq!(node.border_color, Some(runtime.state.config.colors.muted));
}
