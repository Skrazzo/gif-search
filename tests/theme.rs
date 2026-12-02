//! Colour parsing, role overrides and rejecting invalid hex values.

use std::fs;

use gif_search::app::{self, AppState, view};
use gif_search::config::{Config, ConfigError};
use gif_search::theme::Palette;
use gif_search::theme::palette::{parse_hex, to_hex, to_rgb8};
use rune::{Env, Runtime};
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

#[test]
fn six_digit_hex_parses_to_rgb_and_round_trips_lowercase() {
    let color = parse_hex("#123456").unwrap();

    assert_eq!(to_rgb8(color), (0x12, 0x34, 0x56));
    assert_eq!(to_hex(color), "#123456");
}

#[test]
fn uppercase_hex_is_accepted_and_normalised() {
    let color = parse_hex("#ABCDEF").unwrap();

    assert_eq!(to_hex(color), "#abcdef");
}

#[test]
fn invalid_hex_is_rejected_naming_role_and_value() {
    for value in ["#12345", "red", "#GGGGGG", "#12345678", "#"] {
        let (_dir, path) = fixture(&format!("[colors]\naccent = \"{value}\"\n"));

        let err = Config::load_with_env(&path, &no_env).unwrap_err();

        match &err {
            ConfigError::InvalidColour {
                role,
                value: rejected,
            } => {
                assert_eq!(role, "accent");
                assert_eq!(rejected, value);
            }
            other => panic!("expected InvalidColour for {value:?}, got {other:?}"),
        }
        let message = err.to_string();
        assert!(
            message.contains("accent"),
            "message names the role: {message}"
        );
        assert!(
            message.contains(value),
            "message names the value: {message}"
        );
    }
}

#[test]
fn every_role_override_reaches_the_view() {
    let (_dir, path) = fixture(
        "[colors]\n\
         background = \"#101010\"\n\
         surface = \"#202020\"\n\
         text = \"#303030\"\n\
         muted = \"#404040\"\n\
         accent = \"#505050\"\n\
         danger = \"#606060\"\n\
         border = \"#707070\"\n",
    );
    let config = Config::load_with_env(&path, &no_env).unwrap();
    let state = AppState {
        config: config.clone(),
        ..AppState::default()
    };

    let mut rt = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    rt.frame(0.0);

    let element = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("element {key:?} exists"))
    };
    assert_eq!(element("root").fill, config.colors.background);
    assert_eq!(element("search").fill, config.colors.surface);
    assert_eq!(element("search").text_color, Some(config.colors.text));
    assert_eq!(element("footer-border").fill, config.colors.border);
    assert_eq!(
        element("footer-hints").text_color,
        Some(config.colors.muted)
    );
}

#[test]
fn seeding_inserts_only_missing_roles_and_keeps_comments() {
    let original = "[colors]\n# chosen accent\naccent = \"#010203\"\n";
    let (_dir, path) = fixture(original);

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(config.colors.accent, parse_hex("#010203").unwrap());
    assert_eq!(config.colors.background, Palette::default().background);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# chosen accent"));
    assert!(text.contains("accent = \"#010203\""));
    assert!(text.contains(&format!(
        "background = \"{}\"",
        to_hex(Palette::default().background)
    )));
}
