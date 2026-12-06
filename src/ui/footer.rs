//! Footer: per-screen binding hints, or a transient status message.

use rune::tok::type_;
use rune::{Align, Color, Cursor, El, ScrollSpec, Side, Span, col, el, row, text};

use crate::app::{close_shortcuts, on_key, open_shortcuts};
use crate::keybinds::{Action, Combo, Keybinds, SETTINGS_SHORTCUT, SHORTCUTS_SHORTCUT};
use crate::theme::{Palette, RADIUS};
use crate::ui::{grid, modal};

const SHORTCUTS_HINT: &str = "footer-shortcuts";
const SHORTCUTS_TITLE: &str = "Keyboard shortcuts";

/// The screen whose bindings the footer lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Search,
    Import,
}

/// Hints built from the bindings for one screen. Each key sits in
/// square brackets so [`view`] can paint it in the accent colour over the muted description.
pub fn hints(keybinds: &Keybinds, screen: Screen) -> String {
    let key = |action: Action| {
        keybinds
            .get(action)
            .first()
            .map(|combo| format!("[{}]", combo.render()))
    };
    let mut parts = Vec::new();
    let movement: Vec<String> = [
        Action::MoveLeft,
        Action::MoveDown,
        Action::MoveUp,
        Action::MoveRight,
    ]
    .into_iter()
    .filter_map(key)
    .collect();
    if !movement.is_empty() {
        parts.push(format!("{} move", movement.join(" ")));
    }

    // The import grid's `delete` drops a file from the queue and `quit` goes back, so they read
    // "remove" and "back" there. On Klipy results `quit` goes back to the library; only home quits.
    let labelled: &[(Action, &str)] = match screen {
        Screen::Import => &[(Action::Delete, "remove"), (Action::Quit, "back")],
        Screen::Search => &[
            (Action::Copy, "copy"),
            (Action::FocusSearch, "search"),
            (Action::Quit, "back"),
        ],
        Screen::Home => &[
            (Action::Copy, "copy"),
            (Action::FocusSearch, "search"),
            (Action::Quit, "quit"),
        ],
    };
    for (action, label) in labelled {
        if let Some(key) = key(*action) {
            parts.push(format!("{key} {label}"));
        }
    }
    parts.push(format!("[{}] settings", SETTINGS_SHORTCUT.render()));
    parts.join("  ·  ")
}

/// The byte ranges of every `[...]` segment, painted in `color` over the element's base colour.
fn bracket_spans(hints: &str, color: Color) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, character) in hints.char_indices() {
        match character {
            '[' => start = Some(index),
            ']' => {
                if let Some(from) = start.take() {
                    spans.push(Span::new(from, index + 1).color(color));
                }
            }
            _ => {}
        }
    }
    spans
}
pub fn view(colors: Palette, keybinds: &Keybinds, status: Option<&str>, screen: Screen) -> El {
    let (content, color, spans) = match status {
        Some(status) => (status.to_string(), colors.text, Vec::new()),
        None => {
            let hints = hints(keybinds, screen);
            let spans = bracket_spans(&hints, colors.accent);
            (hints, colors.muted, spans)
        }
    };

    let shortcut_hint = format!("[{}] shortcuts", SHORTCUTS_SHORTCUT.render());
    let shortcut_spans = bracket_spans(&shortcut_hint, colors.accent);
    col()
        .key("footer")
        .w_full()
        .child(
            el().key("footer-border")
                .w_full()
                .h(1.0)
                .fill(colors.border),
        )
        .child(
            row()
                .w_full()
                .px(grid::INSET)
                .center_y()
                .child(
                    text(content)
                        .key("footer-hints")
                        .font(type_::LABEL)
                        .color(color)
                        .grow(1.0)
                        .min_w(0.0)
                        .py(8.0)
                        .wrap()
                        .spans(spans),
                )
                .child(
                    el().key(SHORTCUTS_HINT)
                        .role("button")
                        .label(&shortcut_hint)
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .press_on_return()
                        .on_press(open_shortcuts)
                        .child(
                            text(shortcut_hint)
                                .font(type_::LABEL)
                                .color(colors.muted)
                                .spans(shortcut_spans),
                        ),
                ),
        )
}

pub(crate) fn shortcuts(keybinds: &Keybinds, colors: Palette) -> El {
    let shortcuts = Action::ALL.into_iter().map(|action| {
        let label = match action {
            Action::Quit => "quit / back".to_owned(),
            Action::Delete => "delete / remove".to_owned(),
            _ => action.name().replace('_', " "),
        };
        (label, keybinds.get(action))
    });
    let app_shortcuts = [
        (
            "settings".to_owned(),
            std::slice::from_ref(&SETTINGS_SHORTCUT),
        ),
        (
            "shortcuts".to_owned(),
            std::slice::from_ref(&SHORTCUTS_SHORTCUT),
        ),
    ];
    let mut list = col()
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(RADIUS)
        .fill(colors.background)
        .min_h(0.0)
        .shrink()
        .max_h(420.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (label, combos) in shortcuts.chain(app_shortcuts) {
        let keys = if combos.is_empty() {
            "Unbound".to_owned()
        } else {
            combos
                .iter()
                .map(Combo::render)
                .collect::<Vec<_>>()
                .join(" / ")
        };
        list = list.child(
            row()
                .w_full()
                .gap(12.0)
                .justify_between()
                .child(text(label).font(type_::BODY).color(colors.text))
                .child(
                    text(keys)
                        .font(type_::BODY)
                        .color(colors.accent)
                        .shrink()
                        .wrap(),
                ),
        );
    }

    modal::card("shortcuts-card", "shortcuts-title", SHORTCUTS_TITLE, colors)
        .max_w(360.0)
        .min_h(0.0)
        .shrink()
        .child(list)
        .role("dialog")
        .label(SHORTCUTS_TITLE)
        .anchored_fit(SHORTCUTS_HINT, Side::Top, Align::End, 8.0)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .on_key(on_key)
        .modal_tx(true, close_shortcuts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracket_spans_cover_each_key_and_nothing_else() {
        let hints = "[Ctrl+D] delete  ·  [Esc] quit";
        let accent = Color::WHITE;
        let spans = bracket_spans(hints, accent);

        assert_eq!(spans.len(), 2, "{spans:?}");
        for (span, key) in spans.iter().zip(["[Ctrl+D]", "[Esc]"]) {
            let start = hints.find(key).expect("key present");
            assert_eq!(span.start as usize, start);
            assert_eq!(span.end as usize, start + key.len());
            assert_eq!(span.color, Some(accent));
        }
    }
}
