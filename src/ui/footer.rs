//! Footer: per-screen binding hints, or a transient status message.

use rune::tok::type_;
use rune::{Color, El, Span, col, el, text};

use crate::keybinds::{Action, Keybinds, SETTINGS_SHORTCUT};
use crate::theme::Palette;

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
            (Action::CopyOnce, "copy once"),
            (Action::CopyImage, "image"),
            (Action::CopyImageOnce, "image once"),
            (Action::FocusSearch, "search"),
            (Action::Quit, "back"),
        ],
        Screen::Home => &[
            (Action::Copy, "copy"),
            (Action::CopyOnce, "copy once"),
            (Action::CopyImage, "image"),
            (Action::CopyImageOnce, "image once"),
            (Action::Delete, "delete"),
            (Action::Rename, "rename"),
            (Action::Import, "import"),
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
            text(content)
                .key("footer-hints")
                .font(type_::LABEL)
                .color(color)
                .padding(8.0)
                .wrap()
                .spans(spans),
        )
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
