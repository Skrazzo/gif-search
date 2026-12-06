mod common;

use gif_search::app::AppState;
use gif_search::config::Config;
use rune::{Key, KeyEvent, Mods, Runtime};

fn open(runtime: &mut Runtime<AppState>) {
    runtime.key(KeyEvent {
        key: Key::Text(".".into()),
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
    let shortcut = gif_search::keybinds::Combo::parse("ctrl+.").unwrap();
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
fn save_applies_columns_and_persists_the_folder_selected_in_the_picker() {
    let (dir, path) =
        common::config_file("# user comment\ngrid_columns = 4 # column note\ncustom = true\n");
    let folder = dir.path().join("GIF library");
    std::fs::create_dir(&folder).unwrap();
    let mut runtime = common::render(AppState {
        config: Config::load_with_env(&path, &common::no_env).unwrap(),
        config_path: path.clone(),
        ..AppState::default()
    });
    open(&mut runtime);
    runtime.key(KeyEvent {
        key: Key::Text("7".into()),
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
    assert_eq!(runtime.state.config.grid_columns, 7);
    let loaded = Config::load_with_env(&path, &common::no_env).unwrap();
    assert_eq!(loaded.grid_columns, 7);
    assert_eq!(loaded.library_path.as_deref(), folder.to_str());
    assert!(
        runtime.state.library.is_none(),
        "library changes on restart"
    );
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(saved.contains("# user comment"));
    assert!(saved.contains("grid_columns = 7 # column note"));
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
