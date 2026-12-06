use rune::tok::type_;
use rune::{El, FileDialogOptions, TextEdit, Tx, col, row, text, text_input};

use crate::app::AppState;
use crate::theme::{Palette, RADIUS};
use crate::ui::modal;

pub struct Draft {
    pub grid_min_side: TextEdit,
    pub library_path: TextEdit,
    pub return_to_search: bool,
    pub error: Option<String>,
}

pub(crate) fn view(draft: &Draft, colors: Palette) -> El {
    let size = field(
        &draft.grid_min_side,
        "settings-thumbnail-size",
        "Minimum thumbnail size (px)",
        colors,
    )
    .autofocus()
    .on_edit(|state: &mut AppState| &mut state.settings.as_mut().unwrap().grid_min_side)
    .on_submit(crate::app::save_settings);

    let folder = field(
        &draft.library_path,
        "settings-library-folder",
        "Library folder",
        colors,
    )
    .placeholder("Default library folder", colors.muted)
    .on_edit(|state: &mut AppState| &mut state.settings.as_mut().unwrap().library_path)
    .on_submit(crate::app::save_settings);

    let mut card = modal::card("settings-card", colors)
        .child(text("Settings").font(type_::TITLE).color(colors.text))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Minimum thumbnail size (px)")
                        .font(type_::BODY)
                        .color(colors.text),
                )
                .child(size)
                .child(
                    text("Smaller values fit more thumbnails per row.")
                        .font(type_::LABEL)
                        .color(colors.muted)
                        .wrap(),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text("Library folder").font(type_::BODY).color(colors.text))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(folder.grow(1.0).min_w(0.0))
                        .child(
                            modal::button("settings-browse", "Browse…", colors, false)
                                .press_on_return()
                                .on_press_tx(browse),
                        ),
                )
                .child(
                    text("Leave blank for the default folder. Folder changes apply after restart.")
                        .font(type_::LABEL)
                        .color(colors.muted)
                        .w_full()
                        .wrap(),
                ),
        );

    if let Some(error) = &draft.error {
        card = card.child(
            text(error.clone())
                .key("settings-error")
                .font(type_::BODY)
                .color(colors.danger)
                .w_full()
                .wrap(),
        );
    }

    card = card.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                modal::button("settings-cancel", "Cancel", colors, false)
                    .press_on_return()
                    .on_press_tx(crate::app::close_settings),
            )
            .child(
                modal::button("settings-save", "Save", colors, true)
                    .default_button()
                    .on_press_tx(crate::app::save_settings),
            ),
    );

    modal::layer("settings-layer", card, colors)
        .role("dialog")
        .label("Settings")
        .px(16.0)
        .modal_tx(false, crate::app::close_settings)
}

fn field(edit: &TextEdit, key: &'static str, label: &'static str, colors: Palette) -> El {
    text_input(edit, type_::BODY)
        .key(key)
        .label(label)
        .single_line()
        .color(colors.text)
        .w_full()
        .h(40.0)
        .padding(10.0)
        .radius(RADIUS)
        .fill(colors.background)
}

fn browse(state: &mut AppState, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose GIF library folder".into(),
        directory: state
            .library
            .as_ref()
            .map(|library| library.dir().to_path_buf()),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |state: &mut AppState, result, _| {
        let Some(draft) = state.settings.as_mut() else {
            return;
        };
        match result {
            Ok(Some(path)) => match path.to_str() {
                Some(path) => {
                    draft.library_path.replace_text(path);
                    draft.error = None;
                }
                None => draft.error = Some("The folder path must be valid UTF-8.".to_owned()),
            },
            Ok(None) => {}
            Err(error) => draft.error = Some(error.to_string()),
        }
    });
}
