//! Headless behaviour of the reusable modal component.

use std::rc::Rc;

use gif_search::app;
use gif_search::theme::Palette;
use gif_search::ui::modal::{Handlers, Modal, ModalAction, view as modal_view};
use rune::{Cursor, Cx, El, Env, Key, KeyEvent, Runtime, TextEdit, Tx, col, el, text};

#[derive(Default)]
struct TestState {
    modal: Option<Modal>,
    background_presses: usize,
    background_keys: usize,
    submissions: Vec<String>,
    link_urls: Vec<String>,
    primary: usize,
    secondary: usize,
}

fn on_action(state: &mut TestState, action: ModalAction, _tx: &mut Tx) {
    match action {
        ModalAction::Submit(value) => state.submissions.push(value),
        ModalAction::Link(url) => state.link_urls.push(url),
        ModalAction::Primary => state.primary += 1,
        ModalAction::Secondary => state.secondary += 1,
    }
}

fn edit(state: &mut TestState) -> &mut TextEdit {
    &mut state
        .modal
        .as_mut()
        .expect("modal exists")
        .input
        .as_mut()
        .expect("input exists")
        .edit
}

fn view(state: &TestState, _cx: &mut Cx<TestState>) -> El {
    let colors = Palette::default();
    let mut page = col()
        .key("page")
        .w_full()
        .h_full()
        .fill(colors.background)
        .child(
            el().key("background-button")
                .role("button")
                .label("Background")
                .size(200.0, 100.0)
                .focusable(true)
                .fill(colors.surface)
                .on_press(|state: &mut TestState| state.background_presses += 1)
                .on_key(|state: &mut TestState, _key, _tx| {
                    state.background_keys += 1;
                    true
                })
                .child(text("Background")),
        );

    if let Some(modal) = &state.modal {
        page = page.child(modal_view(
            modal,
            colors,
            Handlers {
                edit: Some(edit),
                action: Rc::new(on_action),
            },
        ));
    }
    page
}

fn runtime() -> Runtime<TestState> {
    let mut rt = Runtime::new(
        TestState::default(),
        view,
        app::WINDOW_SIZE,
        Env::new(true, 2.0),
    );
    rt.frame(0.0);
    rt
}

/// External state changes are not tracked by `frame`; `update` marks the view dirty.
fn set_modal(rt: &mut Runtime<TestState>, modal: Modal) {
    rt.update(move |state, _tx| state.modal = Some(modal));
    rt.frame(0.0);
}

fn key(rt: &mut Runtime<TestState>, key_event: KeyEvent) {
    rt.key(key_event);
    for _ in 0..2 {
        rt.frame(1.0 / 60.0);
    }
}

fn escape() -> KeyEvent {
    KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    }
}

fn text_element(rt: &Runtime<TestState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
        .unwrap_or_else(|| panic!("text element {key:?} exists"))
}

#[test]
fn a_plain_modal_renders_title_and_message() {
    let mut rt = runtime();
    set_modal(&mut rt, Modal::new("Heads up", "Something happened."));

    assert_eq!(text_element(&rt, "modal-title"), "Heads up");
    assert_eq!(text_element(&rt, "modal-message"), "Something happened.");
}

#[test]
fn the_layer_behind_receives_no_pointer_or_key_events() {
    let mut rt = runtime();
    let (x, y) = rt.find("background-button").unwrap();
    set_modal(&mut rt, Modal::new("Heads up", "Blocked."));

    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.background_presses, 0, "pointer was blocked");

    key(
        &mut rt,
        KeyEvent {
            key: Key::Text("j".into()),
            mods: Default::default(),
        },
    );
    assert_eq!(rt.state.background_keys, 0, "key was blocked");
}

#[test]
fn typing_goes_into_the_input_and_enter_submits_it() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("API key", "Paste your key.").with_input(),
    );
    assert_eq!(rt.presented_focus_key(), Some("modal-input"));

    key(
        &mut rt,
        KeyEvent {
            key: Key::Text("abc".into()),
            mods: Default::default(),
        },
    );
    key(
        &mut rt,
        KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        },
    );

    assert_eq!(rt.state.submissions, ["abc"]);
}

#[test]
fn the_link_is_labelled_focusable_and_reports_its_url() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("API key", "Needs a key.")
            .with_link("Get a free key", "https://partner.klipy.com/api-keys"),
    );

    let link = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("modal-link"))
        .expect("link exists");
    assert_eq!(link.role, "link");
    assert_eq!(link.label.as_deref(), Some("Get a free key"));
    assert!(link.focusable, "link takes focus");

    let (x, y) = rt.find("modal-link").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..2 {
        rt.frame(1.0 / 60.0);
    }

    assert_eq!(rt.state.link_urls, ["https://partner.klipy.com/api-keys"]);
}

#[test]
fn hovering_the_link_and_every_button_shows_the_pointer_cursor() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("Question", "Continue?")
            .with_link("Docs", "https://example.com")
            .with_secondary("Quit"),
    );

    for key in ["modal-link", "modal-secondary", "modal-primary"] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} exists"));
        rt.pointer_move(x, y);
        assert_eq!(rt.cursor(), Cursor::Pointer, "{key} shows a pointing hand");
    }
}

#[test]
fn a_secondary_button_dismisses_and_escape_dismisses_when_it_exists() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("Question", "Continue?").with_secondary("Quit"),
    );

    key(&mut rt, escape());

    assert_eq!(rt.state.secondary, 1);
}

#[test]
fn escape_is_ignored_without_a_secondary_action() {
    let mut rt = runtime();
    set_modal(&mut rt, Modal::new("Cannot close", "Fix it first."));

    key(&mut rt, escape());

    assert_eq!(rt.state.secondary, 0);
    assert!(rt.find("modal-card").is_some(), "modal stays mounted");
}

#[test]
fn a_long_message_wraps_and_keeps_the_buttons_in_frame() {
    let mut rt = runtime();
    set_modal(&mut rt, Modal::new("Long", "word ".repeat(600)));

    let message = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("modal-message"))
        .expect("message exists");
    assert!(message.wrap, "long messages wrap");

    for key in ["modal-primary", "modal-secondary"] {
        let Some(([x, y, width, height], _)) = rt.presented(key) else {
            continue;
        };
        assert!(
            x >= 0.0 && y >= 0.0,
            "{key} starts inside the frame: {x},{y}"
        );
        assert!(
            x + width <= app::WINDOW_SIZE.0 + 0.5 && y + height <= app::WINDOW_SIZE.1 + 0.5,
            "{key} stays inside {:?}: {x},{y},{width},{height}",
            app::WINDOW_SIZE
        );
    }
}

#[test]
fn a_dismissable_modal_closes_on_escape_without_a_secondary_button() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("Rename", "New name.").with_input().dismissable(),
    );

    key(&mut rt, escape());

    assert_eq!(rt.state.secondary, 1, "Escape reports the dismissal");
    assert!(rt.find("modal-secondary").is_none(), "no second button");
}

#[test]
fn the_card_input_and_buttons_share_the_8_radius() {
    let mut rt = runtime();
    set_modal(
        &mut rt,
        Modal::new("Rename", "New name.")
            .with_input()
            .with_secondary("Cancel"),
    );
    for key in [
        "modal-card",
        "modal-input",
        "modal-primary",
        "modal-secondary",
    ] {
        let radius = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} shows"))
            .radius;
        assert_eq!(radius, 8.0, "{key}");
    }
}
