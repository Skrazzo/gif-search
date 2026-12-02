//! Headless smoke test: the app renders without a display server and exposes its
//! stable element keys.

use gif_search::app::{self, AppState, view};
use gif_search::keybinds::Action;
use rune::{Env, Runtime};

const WINDOW: (f32, f32) = app::WINDOW_SIZE;

fn runtime() -> Runtime<AppState> {
    let mut rt = Runtime::new(AppState::default(), view, WINDOW, Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

#[test]
fn renders_one_frame_without_panicking() {
    let rt = runtime();
    assert!(rt.viewport.0 > 0.0 && rt.viewport.1 > 0.0);
}

#[test]
fn stable_keys_resolve() {
    let rt = runtime();
    assert!(rt.find("search").is_some(), "search field has a stable key");
    assert!(rt.find("grid").is_some(), "grid has a stable key");
    assert!(rt.find("footer").is_some(), "footer has a stable key");
}

#[test]
fn footer_renders_the_copy_binding() {
    let rt = runtime();
    let hints = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("footer-hints"))
        .and_then(|e| e.text)
        .expect("footer hints text exists");
    let combo = AppState::default()
        .config
        .keybinds
        .get(Action::Copy)
        .first()
        .expect("Copy has a default binding")
        .render();
    assert!(
        hints
            .split("  ·  ")
            .any(|part| part == format!("{combo} Copy")),
        "footer hints should contain the configured copy binding, got {hints:?}"
    );
}
