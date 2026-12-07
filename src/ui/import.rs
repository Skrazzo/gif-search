//! The import screen's drop zone and controls. The queued files show in the shared grid under
//! them ([`crate::ui::grid::view`]), so only the visible rows decode.

use std::path::Path;

use rune::tok::type_;
use rune::{
    Cursor, DragOperation, DragOperations, DropFeedback, El, FileDialogOptions, Shape, Tx,
    canvas_with, col, el, row, text,
};

use crate::app::{AppState, Mode, STATUS_SKIPPED};
use crate::theme::{Palette, RADIUS};
use crate::ui::{grid, modal};

/// The image formats import accepts, lower-case and without dots.
pub const EXTENSIONS: &[&str] = &["gif", "webp", "png", "jpg", "jpeg"];

/// The checkbox's side and its check mark's stroke.
pub const CHECKBOX_SIDE: f32 = 16.0;
pub const CHECK_STROKE: f32 = 2.0;

/// Whether `path` has an extension import accepts.
pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|accepted| extension.eq_ignore_ascii_case(accepted))
        })
}

/// The drop zone and import controls, including progress while a batch runs.
pub fn view(state: &AppState, colors: Palette) -> El {
    let drop = col()
        .key("import-drop")
        .role("group")
        .label("Drop files to import")
        .w_full()
        .h(110.0)
        .center()
        .radius(RADIUS)
        .border(1.0, colors.border)
        .fill(colors.surface)
        .accepts_extensions(EXTENSIONS)
        .drop_feedback(|_: &AppState, _: &rune::DropInfo<'_>| drop_feedback())
        .on_drop_files(
            |state: &mut AppState, files: &[std::path::PathBuf], _tx: &mut Tx| {
                state.add_import_files(files);
            },
        )
        // Files the filter refuses still reach the queue's guard, which counts them as skipped.
        .on_drop_rejected(
            |state: &mut AppState, files: &[std::path::PathBuf], _tx: &mut Tx| {
                state.add_import_files(files);
            },
        )
        .child(
            text("Drop GIFs, WebP, PNG or JPEG here")
                .font(type_::BODY)
                .color(colors.muted),
        );

    let compress = checkbox(
        "import-compress",
        "Compress GIFs",
        state.import_compress,
        colors,
    )
    .on_press(|state: &mut AppState| state.import_compress = !state.import_compress);

    let start = row()
        .key("import-start")
        .role("button")
        .label("Import")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .padding(10.0)
        .radius(RADIUS)
        .fill(colors.accent)
        .on_press(|state: &mut AppState| state.start_import())
        .child(text("Import").font(type_::BODY).color(colors.background));

    let browse = modal::button("import-browse", "Browse…", colors, false)
        .fill(colors.surface)
        .border(1.0, colors.border)
        .disabled(state.import_running)
        .on_press_tx(|state: &mut AppState, tx: &mut Tx| {
            if state.import_running {
                return;
            }
            let options = FileDialogOptions {
                title: "Choose files to import".into(),
                ..Default::default()
            }
            .filter("GIF and image files", EXTENSIONS);
            tx.open_files(options, |state: &mut AppState, result, tx| {
                if state.mode != Mode::Import || state.import_running {
                    return;
                }
                match result {
                    Ok(Some(paths)) => state.add_import_files(&paths),
                    Ok(None) => {}
                    Err(error) => {
                        state.status = Some(format!("Could not browse files: {error}"));
                        state.status_until = tx.clock() + 5.0;
                    }
                }
            });
        });

    let mut controls = row()
        .key("import-controls")
        .w_full()
        .gap(16.0)
        .center_y()
        .child(start)
        .child(browse)
        .child(compress);
    if let Some((done, total)) = state.import_progress {
        let fraction = if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        };
        // Grow factors split the track: the filled part takes `fraction` of its width.
        controls = controls.child(
            row()
                .key("import-progress-row")
                .grow(1.0)
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .key("import-progress")
                        .grow(1.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(colors.surface)
                        .child(
                            el().key("import-progress-fill")
                                .grow(fraction)
                                .h(6.0)
                                .radius(3.0)
                                .fill(colors.accent),
                        )
                        .child(el().grow(1.0 - fraction)),
                )
                .child(
                    text(format!("{done} / {total}"))
                        .key("import-progress-text")
                        .font(type_::LABEL)
                        .color(colors.muted),
                ),
        );
    }
    let skipped = state.import_skipped_total();
    if skipped > 0 {
        controls = controls.child(
            text(format!("{skipped} {STATUS_SKIPPED}"))
                .key("import-skipped")
                .font(type_::LABEL)
                .color(colors.danger),
        );
    }

    col()
        .key("import")
        .w_full()
        .px(grid::INSET)
        .pt(grid::TOP)
        .gap(12.0)
        .child(drop)
        .child(controls)
}

/// The check mark's polyline in its box: a short stroke down to the bottom third, then a long
/// one up to the top right.
pub fn check_points([width, height]: [f32; 2]) -> Vec<[f32; 2]> {
    vec![
        [width * 0.22, height * 0.52],
        [width * 0.42, height * 0.72],
        [width * 0.78, height * 0.30],
    ]
}

/// The drop operation offered to the OS. File managers default a local drag to Move and the
/// compositor keeps reporting Move even when only Copy is advertised; accepting both makes the
/// drop deliverable, while Copy is preferred so sources and compositors that honour it never
/// think the original was moved. Importing always reads the files and writes copies.
pub fn drop_feedback() -> DropFeedback {
    DropFeedback::copy()
        .accepts(DragOperations::COPY | DragOperations::MOVE)
        .prefers(DragOperation::Copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_manager_drags_are_accepted_as_copies() {
        let feedback = drop_feedback();
        assert_eq!(feedback.operation(), Some(DragOperation::Copy));
        assert!(
            feedback.accepted_operations().contains(DragOperation::Copy),
            "a plain copy is accepted"
        );
        assert!(
            feedback.accepted_operations().contains(DragOperation::Move),
            "Dolphin's Move default must be advertised or the drop is never delivered"
        );
    }
}

pub(crate) fn checkbox(key: &str, label: &'static str, checked: bool, colors: Palette) -> El {
    let square = el()
        .key(format!("{key}-box"))
        .size(CHECKBOX_SIDE, CHECKBOX_SIDE)
        .radius(3.0)
        .border(1.0, colors.muted);
    let square = if checked {
        square.fill(colors.accent).child(
            canvas_with(move |size: [f32; 2], _scale: f32| {
                Shape::new().stroke(check_points(size), CHECK_STROKE, colors.background)
            })
            .key(format!("{key}-check"))
            .size(CHECKBOX_SIDE, CHECKBOX_SIDE),
        )
    } else {
        square.fill(colors.surface)
    };
    row()
        .key(key.to_owned())
        .role("checkbox")
        .label(label)
        .checked(checked)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .gap(8.0)
        .center_y()
        .child(square)
        .child(text(label).font(type_::BODY).color(colors.text))
}
