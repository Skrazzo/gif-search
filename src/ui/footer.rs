//! Footer: per-screen binding hints, or a transient status message.

use rune::tok::type_;
use rune::{Color, El, Span, col, el, text};

use crate::keybinds::{Action, Keybinds};
use crate::theme::Palette;

/// The screen whose bindings the footer lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Search,
    Import,
}

/// Hints built from the configured bindings for one screen, never hard-coded. Each key sits in
/// square brackets so [`view`] can paint it in the accent colour over the muted description.
pub fn hints(keybinds: &Keybinds, screen: Screen) -> String {
    let mut parts = Vec::new();
    let movement: Vec<String> = [
        Action::MoveLeft,
        Action::MoveDown,
        Action::MoveUp,
        Action::MoveRight,
    ]
    .iter()
    .filter_map(|action| {
        keybinds
            .get(*action)
            .first()
            .map(|combo| format!("[{}]", combo.render()))
    })
    .collect();
    if !movement.is_empty() {
        parts.push(format!("{} move", movement.join(" ")));
    }

    // The import grid's `delete` drops a file from the queue and `quit` goes back, so they read
    // "remove" and "back" there.
    if screen == Screen::Import {
        for (action, label) in [(Action::Delete, "remove"), (Action::Quit, "back")] {
            if let Some(combo) = keybinds.get(action).first() {
                parts.push(format!("[{}] {label}", combo.render()));
            }
        }
        return parts.join("  ·  ");
    }

    for (action, label) in [
        (Action::Copy, "copy"),
        (Action::CopyOnce, "copy once"),
        (Action::CopyImage, "image"),
        (Action::CopyImageOnce, "image once"),
    ] {
        if let Some(combo) = keybinds.get(action).first() {
            parts.push(format!("[{}] {label}", combo.render()));
        }
    }

    if screen == Screen::Home {
        for (action, label) in [
            (Action::Delete, "delete"),
            (Action::Rename, "rename"),
            (Action::Import, "import"),
        ] {
            if let Some(combo) = keybinds.get(action).first() {
                parts.push(format!("[{}] {label}", combo.render()));
            }
        }
    }

    // On Klipy results `quit` goes back to the library; only home quits.
    let quit = if screen == Screen::Search {
        "back"
    } else {
        "quit"
    };
    for (action, label) in [(Action::FocusSearch, "search"), (Action::Quit, quit)] {
        if let Some(combo) = keybinds.get(action).first() {
            parts.push(format!("[{}] {label}", combo.render()));
        }
    }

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
