//! Combo parsing, matching, rendering and config validation of keybindings.

use std::fs;

use gif_search::config::{Config, ConfigError};
use gif_search::keybinds::{Action, Combo, ComboKey, Keybinds, Platform};
use rune::{Key, KeyEvent, Mods};
use tempfile::TempDir;

fn no_env(_: &str) -> Option<String> {
    None
}

fn fixture(contents: &str) -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, contents).unwrap();
    (dir, path)
}

fn event(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn plain(key: Key) -> KeyEvent {
    event(key, Mods::default())
}

/// Turns a configured binding into the key event it stands for. Tests derive events from the
/// bindings themselves instead of repeating the defaults as data.
fn event_for(combo: &Combo) -> KeyEvent {
    let key = match combo.key {
        ComboKey::Text(c) => Key::Text(c.to_string()),
        ComboKey::Enter => Key::Enter,
        ComboKey::Escape => Key::Escape,
        ComboKey::Left => Key::Left,
        ComboKey::Right => Key::Right,
        ComboKey::Up => Key::Up,
        ComboKey::Down => Key::Down,
    };
    event(
        key,
        Mods {
            shift: combo.shift,
            cmd: combo.cmd,
            alt: combo.alt,
            ctrl: combo.ctrl,
            ..Mods::default()
        },
    )
}

#[test]
fn every_action_has_a_default_the_app_recognises() {
    let keybinds = Keybinds::default();

    for action in Action::ALL {
        let combos = keybinds.get(action);
        assert!(!combos.is_empty(), "{action:?} has a default binding");
        for combo in combos {
            assert!(
                combo.matches(&event_for(combo)),
                "{action:?} recognises its default {}",
                combo.render()
            );
        }
    }
}

#[test]
fn rendering_is_a_pure_function_of_the_combo() {
    assert_eq!(
        Combo::parse("ctrl+shift+alt+enter")
            .unwrap()
            .render_on(Platform::Linux),
        "Ctrl+Alt+Shift+Enter"
    );
    assert_eq!(
        Combo::parse("ctrl+shift+enter")
            .unwrap()
            .render_on(Platform::Mac),
        "⌃⇧↵"
    );
    assert_eq!(Combo::parse("left").unwrap().render_on(Platform::Mac), "←");
    assert_eq!(Combo::parse("esc").unwrap().render_on(Platform::Mac), "⎋");
}

#[test]
fn plain_h_matches_only_the_bare_key() {
    let combo = Combo::parse("h").unwrap();

    assert!(combo.matches(&plain(Key::Text("h".into()))));
    assert!(!combo.matches(&event(
        Key::Text("h".into()),
        Mods {
            shift: true,
            ..Mods::default()
        }
    )));
    assert!(!combo.matches(&plain(Key::Text("j".into()))));
}

#[test]
fn duplicate_bindings_across_actions_are_an_error_naming_both() {
    let (_dir, path) = fixture("[keybinds]\ncopy = \"x\"\ncopy_once = \"x\"\n");

    let err = Config::load_with_env(&path, &no_env).unwrap_err();

    match &err {
        ConfigError::DuplicateBinding {
            combo,
            first,
            second,
            ..
        } => {
            assert_eq!(combo, "X");
            assert_eq!((first.as_str(), second.as_str()), ("copy", "copy_once"));
        }
        other => panic!("expected DuplicateBinding, got {other:?}"),
    }
    let message = err.to_string();
    assert!(
        message.contains("copy") && message.contains("copy_once"),
        "{message}"
    );
}

#[test]
fn unknown_action_name_is_an_error() {
    let (_dir, path) = fixture("[keybinds]\nfly = \"f\"\n");

    let err = Config::load_with_env(&path, &no_env).unwrap_err();

    match &err {
        ConfigError::UnknownAction { action, .. } => assert_eq!(action, "fly"),
        other => panic!("expected UnknownAction, got {other:?}"),
    }
}

#[test]
fn unknown_modifier_and_key_are_errors_naming_the_token() {
    for (binding, token) in [("hyper+enter", "hyper"), ("enterprise", "enterprise")] {
        let (_dir, path) = fixture(&format!("[keybinds]\ncopy = \"{binding}\"\n"));

        let err = Config::load_with_env(&path, &no_env).unwrap_err();

        assert!(
            matches!(err, ConfigError::InvalidKeybinding { .. }),
            "{err:?}"
        );
        assert!(err.to_string().contains(token), "{err} should name {token}");
    }
}

#[test]
fn string_and_array_forms_both_parse() {
    let (_dir, path) = fixture("[keybinds]\ncopy = [\"ctrl+c\", \"y\"]\nquit = \"q\"\n");

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(
        config.keybinds.get(Action::Copy),
        [Combo::parse("ctrl+c").unwrap(), Combo::parse("y").unwrap()].as_slice()
    );
    assert_eq!(
        config.keybinds.get(Action::Quit),
        [Combo::parse("q").unwrap()].as_slice()
    );
}
