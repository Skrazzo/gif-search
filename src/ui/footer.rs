//! Footer: binding hints, or a transient status message.

use rune::tok::type_;
use rune::{El, col, el, text};

use crate::keybinds::{Action, Keybinds};
use crate::theme::Palette;

/// Hints built from the configured bindings, never hard-coded.
pub fn hints(keybinds: &Keybinds) -> String {
    let mut parts = Vec::new();

    let movement: Vec<String> = [
        Action::MoveLeft,
        Action::MoveDown,
        Action::MoveUp,
        Action::MoveRight,
    ]
    .iter()
    .filter_map(|action| keybinds.get(*action).first().map(|combo| combo.render()))
    .collect();
    if !movement.is_empty() {
        parts.push(format!("{} Move", movement.join("/")));
    }

    for (action, label) in [
        (Action::Copy, "Copy"),
        (Action::CopyOnce, "Copy once"),
        (Action::CopyImage, "Image"),
        (Action::CopyImageOnce, "Image once"),
        (Action::Delete, "Delete"),
        (Action::Import, "Import"),
        (Action::FocusSearch, "Search"),
        (Action::Quit, "Quit"),
    ] {
        if let Some(combo) = keybinds.get(action).first() {
            parts.push(format!("{} {label}", combo.render()));
        }
    }

    parts.join("  ·  ")
}

pub fn view(colors: Palette, keybinds: &Keybinds, status: Option<&str>) -> El {
    let (content, color) = match status {
        Some(status) => (status.to_string(), colors.text),
        None => (hints(keybinds), colors.muted),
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
                .wrap(),
        )
}
