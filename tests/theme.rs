//! Colour parsing, role overrides and rejecting invalid hex values.

mod common;

use std::fs;

use common::{config_file, element, no_env};
use gif_search::app::{self, AppState, DeleteArm, Mode, view};
use gif_search::config::{Config, ConfigError};
use gif_search::klipy::GifResult;
use gif_search::library::Kind;
use gif_search::theme::Palette;
use gif_search::theme::palette::{parse_hex, to_hex, to_rgb8};
use gif_search::ui::modal::Modal;
use rune::{Env, Runtime, TextEdit};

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
        let (_dir, path) = config_file(&format!("[colors]\naccent = \"{value}\"\n"));

        let err = Config::load_with_env(&path, &no_env).unwrap_err();

        match &err {
            ConfigError::InvalidColour {
                role,
                value: rejected,
                ..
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
    let (_dir, path) = config_file(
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
    assert_eq!(element("header-divider").fill, config.colors.border);
    assert_eq!(element("search").text_color, Some(config.colors.text));
    assert_eq!(element("footer-border").fill, config.colors.border);
    assert_eq!(
        element("footer-hints").text_color,
        Some(config.colors.muted)
    );
}

/// Seven distinct colours, so a role read from the wrong place is visible.
fn sentinel_palette() -> Palette {
    Palette {
        background: parse_hex("#010101").unwrap(),
        surface: parse_hex("#020202").unwrap(),
        text: parse_hex("#030303").unwrap(),
        muted: parse_hex("#040404").unwrap(),
        accent: parse_hex("#050505").unwrap(),
        danger: parse_hex("#060606").unwrap(),
        border: parse_hex("#070707").unwrap(),
    }
}

fn sentinel_item() -> GifResult {
    GifResult {
        id: "x".to_string(),
        title: "X".to_string(),
        file: Some(std::path::PathBuf::from("/tmp/opencode/x.gif")),
        kind: Some(Kind::Gif),
        ..GifResult::default()
    }
}

fn render(state: AppState) -> Runtime<AppState> {
    let mut rt = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn text_colour(rt: &Runtime<AppState>, label: &str) -> Option<rune::Color> {
    rt.elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(label))
        .and_then(|element| element.text_color)
}

fn assert_modal_divider_uses_border(rt: &Runtime<AppState>, title: &str) {
    let title = element(rt, title);
    let [_, title_y, _, title_height] = title.rect;
    let divider = rt
        .elements()
        .into_iter()
        .find(|el| {
            el.parent == title.parent && el.rect[1] >= title_y + title_height && el.rect[3] == 1.0
        })
        .expect("divider below the modal title");
    assert_eq!(divider.fill, rt.state.config.colors.border);
}

#[test]
fn the_home_screen_paints_roles_from_the_config() {
    let colors = sentinel_palette();
    let item = sentinel_item();
    let mut state = AppState {
        items: vec![item.clone()],
        delete_armed: Some(DeleteArm {
            id: item.id.clone(),
            kind: Kind::Gif,
            until: f64::INFINITY,
        }),
        ..AppState::default()
    };
    state.config.colors = colors;
    let mut rt = render(state);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }

    assert_eq!(element(&rt, "root").fill, colors.background);
    assert_eq!(element(&rt, "header-divider").fill, colors.border);
    assert_eq!(element(&rt, "search").text_color, Some(colors.text));
    assert_eq!(element(&rt, "footer-border").fill, colors.border);
    assert_eq!(element(&rt, "footer-hints").text_color, Some(colors.muted));
    let cell = element(&rt, "box-cell-x-gif");
    assert_eq!(cell.fill, colors.surface, "the cell surface");
    assert_eq!(
        element(&rt, "ring-cell-x-gif").border_color,
        Some(colors.danger),
        "the armed border is danger"
    );
    assert_eq!(text_colour(&rt, "X"), Some(colors.text), "the cell title");
}

#[test]
fn the_search_screen_paints_roles_from_the_config() {
    let colors = sentinel_palette();
    let mut state = AppState {
        mode: Mode::Search,
        query: TextEdit::new("cats"),
        search_query: "cats".to_string(),
        items: vec![sentinel_item()],
        ..AppState::default()
    };
    state.config.colors = colors;
    let rt = render(state);

    assert_eq!(element(&rt, "root").fill, colors.background);
    assert_eq!(element(&rt, "header-divider").fill, colors.border);
    assert_eq!(
        element(&rt, "ring-cell-x-gif").border_color,
        Some(colors.accent),
        "the selected result border is accent"
    );
    assert_eq!(element(&rt, "footer-hints").text_color, Some(colors.muted));
}

#[test]
fn the_import_screen_paints_roles_from_the_config() {
    let colors = sentinel_palette();
    let mut state = AppState::default();
    state.config.colors = colors;
    state.open_import();
    let rt = render(state);

    assert_eq!(element(&rt, "root").fill, colors.background);
    let drop = element(&rt, "import-drop");
    assert_eq!(drop.fill, colors.surface);
    assert_eq!(drop.border_color, Some(colors.border));
    assert_eq!(
        element(&rt, "import-compress-box").fill,
        colors.accent,
        "the checked box is accent"
    );
    assert_eq!(element(&rt, "footer-hints").text_color, Some(colors.muted));
    assert_eq!(
        text_colour(&rt, "Import files"),
        Some(colors.text),
        "the screen title"
    );
}

#[test]
fn the_modal_paints_roles_from_the_config() {
    let colors = sentinel_palette();
    let mut state = AppState {
        mode: Mode::ApiKeyModal,
        modal: Some(
            Modal::new("Key", "Paste it")
                .with_link("Get key", "https://example.test")
                .with_input()
                .with_primary("Save"),
        ),
        ..AppState::default()
    };
    state.config.colors = colors;
    let rt = render(state);

    assert_eq!(element(&rt, "modal-backdrop").fill, colors.background);
    let card = element(&rt, "modal-card");
    assert_eq!(card.fill, colors.surface);
    assert_eq!(card.border_color, Some(colors.border));
    assert_eq!(element(&rt, "modal-title").text_color, Some(colors.text));
    assert_modal_divider_uses_border(&rt, "modal-title");
    assert_eq!(element(&rt, "modal-input").fill, colors.background);
    assert_eq!(element(&rt, "modal-primary").fill, colors.accent);
    assert_eq!(
        text_colour(&rt, "Get key"),
        Some(colors.accent),
        "the link text"
    );
    assert_eq!(
        text_colour(&rt, "Save"),
        Some(colors.background),
        "the primary button's label contrasts the accent"
    );
}

#[test]
fn settings_and_shortcuts_use_the_configured_modal_divider() {
    use gif_search::keybinds::{SETTINGS_SHORTCUT, SHORTCUTS_SHORTCUT};

    let colors = sentinel_palette();
    for (shortcut, title) in [
        (SETTINGS_SHORTCUT, "settings-title"),
        (SHORTCUTS_SHORTCUT, "shortcuts-title"),
    ] {
        let mut state = AppState::default();
        state.config.colors = colors;
        let mut rt = common::render(state);
        rt.key(common::key_event(&shortcut));
        common::advance(&mut rt, 4);
        assert_modal_divider_uses_border(&rt, title);
    }
}

#[test]
fn seeding_inserts_only_missing_roles_and_keeps_comments() {
    let original = "[colors]\n# chosen accent\naccent = \"#010203\"\n";
    let (_dir, path) = config_file(original);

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
