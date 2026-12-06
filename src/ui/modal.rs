//! One modal component for requirement errors, config errors and API-key input.

use std::rc::Rc;

use rune::tok::type_;
use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

use crate::theme::{Palette, RADIUS};

/// A labelled link shown inside a modal. The URL is handed to the app's action handler; the
/// component never launches a browser itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// The editable field of an input modal. Rune needs its `TextEdit` to live in state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModalInput {
    pub edit: TextEdit,
}

/// What the user did to the modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModalAction {
    /// An input value was submitted (Enter, or the primary button).
    Submit(String),
    /// The labelled link was activated; carries the URL.
    Link(String),
    /// The primary button was pressed on a modal without an input.
    Primary,
    /// The secondary button, or Escape/outside click when a secondary exists or the modal is
    /// dismissable.
    Secondary,
}

/// A modal's content and shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Modal {
    pub title: String,
    pub message: String,
    pub link: Option<Link>,
    pub input: Option<ModalInput>,
    pub primary: String,
    pub secondary: Option<String>,
    /// Escape and an outside click dismiss it even without a secondary button.
    pub dismissable: bool,
}

impl Modal {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            link: None,
            input: None,
            primary: "OK".to_string(),
            secondary: None,
            dismissable: false,
        }
    }

    pub fn with_link(mut self, label: impl Into<String>, url: impl Into<String>) -> Self {
        self.link = Some(Link {
            label: label.into(),
            url: url.into(),
        });
        self
    }

    pub fn with_input(mut self) -> Self {
        self.input = Some(ModalInput::default());
        self
    }

    pub fn with_primary(mut self, label: impl Into<String>) -> Self {
        self.primary = label.into();
        self
    }

    pub fn dismissable(mut self) -> Self {
        self.dismissable = true;
        self
    }

    pub fn with_secondary(mut self, label: impl Into<String>) -> Self {
        self.secondary = Some(label.into());
        self
    }
}

/// The app callback a modal's controls invoke.
pub type ActionHandler<S> = Rc<dyn Fn(&mut S, ModalAction, &mut Tx)>;

/// State access and actions supplied by the app hosting the modal.
pub struct Handlers<S: 'static> {
    /// Required when `modal.input` is set: gives the field its `TextEdit`.
    pub edit: Option<fn(&mut S) -> &mut TextEdit>,
    pub action: ActionHandler<S>,
}

/// Renders a blocking modal over its host. The layer behind receives no pointer or key events;
/// Escape is ignored unless a secondary action exists or the modal is dismissable.
pub fn view<S: 'static>(modal: &Modal, colors: Palette, handlers: Handlers<S>) -> El {
    let mut card = col()
        .key("modal-card")
        .w(560.0)
        .max_h(680.0)
        .gap(16.0)
        .padding(24.0)
        .radius(RADIUS)
        .fill(colors.surface)
        .border(1.0, colors.border)
        .child(
            text(modal.title.clone())
                .key("modal-title")
                .font(type_::TITLE)
                .color(colors.text),
        )
        .child(
            col()
                .key("modal-message-box")
                .w_full()
                .min_h(0.0)
                .max_h(360.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    text(modal.message.clone())
                        .key("modal-message")
                        .font(type_::BODY)
                        .color(colors.text)
                        .w_full()
                        .wrap(),
                ),
        );

    if let Some(link) = &modal.link {
        let action = handlers.action.clone();
        let url = link.url.clone();
        card = card.child(
            el().key("modal-link")
                .role("link")
                .label(link.label.clone())
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .padding(4.0)
                .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                    action(state, ModalAction::Link(url.clone()), tx);
                })
                .child(
                    text(link.label.clone())
                        .font(type_::BODY)
                        .color(colors.accent),
                ),
        );
    }

    if let Some(input) = &modal.input {
        let edit = handlers.edit.expect("an input modal needs Handlers::edit");
        let on_enter = handlers.action.clone();
        let field = text_input(&input.edit, type_::BODY)
            .key("modal-input")
            .label(&modal.title)
            .single_line()
            .autofocus()
            .placeholder("Paste here", colors.muted)
            .color(colors.text)
            .w_full()
            .h(40.0)
            .padding(10.0)
            .radius(RADIUS)
            .fill(colors.background)
            .on_edit(edit)
            .on_submit(move |state: &mut S, _tx| {
                let value = edit(state).text.clone();
                on_enter(state, ModalAction::Submit(value), _tx);
            });
        card = card.child(field);
    }

    let mut buttons = row().key("modal-buttons").w_full().justify_end().gap(8.0);

    if let Some(label) = &modal.secondary {
        let action = handlers.action.clone();
        buttons = buttons.child(
            el().key("modal-secondary")
                .role("button")
                .label(label.clone())
                .focusable(true)
                .cursor(Cursor::Pointer)
                .padding(10.0)
                .radius(RADIUS)
                .fill(colors.background)
                .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                    action(state, ModalAction::Secondary, tx);
                })
                .child(text(label.clone()).font(type_::BODY).color(colors.text)),
        );
    }

    let action = handlers.action.clone();
    let primary = el()
        .key("modal-primary")
        .role("button")
        .label(modal.primary.clone())
        .focusable(true)
        .default_button()
        .cursor(Cursor::Pointer)
        .padding(10.0)
        .radius(RADIUS)
        .fill(colors.accent)
        .child(
            text(modal.primary.clone())
                .font(type_::BODY)
                .color(colors.background),
        );

    let primary = if modal.input.is_some() {
        let edit = handlers.edit.expect("an input modal needs Handlers::edit");
        primary.on_press_tx(move |state: &mut S, tx: &mut Tx| {
            let value = edit(state).text.clone();
            action(state, ModalAction::Submit(value), tx);
        })
    } else {
        primary
            .autofocus()
            .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                action(state, ModalAction::Primary, tx);
            })
    };
    card = card.child(buttons.child(primary));

    let layer = col()
        .key("modal-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .child(
            el().key("modal-backdrop")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(colors.background)
                .opacity(0.85),
        )
        .child(card);

    if modal.secondary.is_some() || modal.dismissable {
        let dismiss = handlers.action.clone();
        layer.modal_tx(true, move |state: &mut S, tx: &mut Tx| {
            dismiss(state, ModalAction::Secondary, tx);
        })
    } else {
        layer.modal_trap()
    }
}
