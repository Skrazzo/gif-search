mod common;

use gif_search::app::AppState;
use gif_search::config::Config;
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
fn shortcuts_opens_above_its_hint_and_shows_all_alternate_bindings() {
    use gif_search::keybinds::{Action, Combo};
    let mut state = AppState::default();
    let combos = [
        Combo::parse("alt+x").unwrap(),
        Combo::parse("alt+y").unwrap(),
    ];
    let copy_once = combos
        .iter()
        .map(Combo::render)
        .collect::<Vec<_>>()
        .join(" / ");
    state.config.keybinds.set(Action::CopyOnce, combos.to_vec());
    let mut runtime = common::render(state);
    assert!(!common::footer_text(&runtime).contains("copy once"));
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
    assert!(
        runtime
            .elements()
            .iter()
            .any(|el| el.text.as_deref() == Some(copy_once.as_str()))
    );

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
