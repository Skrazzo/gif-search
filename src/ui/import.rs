//! The import screen: drop zone, picker, previews and the compress option.
//!
//! Previews share [`crate::ui::media::Media`] with the grid: only the visible preview rows
//! decode, so dropping hundreds of files stays cheap.

use std::path::Path;

use rune::tok::type_;
use rune::{
    Cursor, DragOperation, DragOperations, DropFeedback, El, FileDialogOptions, ScrollSpec,
    SurfaceFit, Tx, col, el, row, text,
};

use crate::app::AppState;
use crate::theme::Palette;
use crate::ui::grid;
use crate::ui::media;

/// The image formats import accepts, lower-case and without dots.
pub const EXTENSIONS: &[&str] = &["gif", "webp", "png", "jpg", "jpeg"];

/// One preview row's height: the thumbnail box plus the list padding.
pub const PREVIEW_HEIGHT: f32 = 56.0;

/// The largest thumbnail box inside a preview row.
pub const PREVIEW_IMAGE: f32 = 44.0;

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

pub fn view(state: &AppState, colors: Palette, scale: f32) -> El {
    let drop = col()
        .key("import-drop")
        .role("group")
        .label("Drop files to import")
        .w_full()
        .h(110.0)
        .center()
        .radius(8.0)
        .border(1.0, colors.border)
        .fill(colors.surface)
        .accepts_extensions(EXTENSIONS)
        .drop_feedback(|_: &AppState, _: &rune::DropInfo<'_>| drop_feedback())
        .on_drop_files(
            |state: &mut AppState, files: &[std::path::PathBuf], _tx: &mut Tx| {
                state.add_import_files(files);
            },
        )
        .child(
            text("Drop GIFs, WebP, PNG or JPEG here")
                .font(type_::BODY)
                .color(colors.muted),
        );

    let choose = button("import-choose", "Choose files", colors).on_press_tx(
        |_state: &mut AppState, tx: &mut Tx| {
            tx.open_file(
                FileDialogOptions::new().filter("Images", EXTENSIONS),
                |state: &mut AppState, result: rune::FileDialogResult, _tx: &mut Tx| {
                    if let Ok(Some(path)) = result {
                        state.add_import_files(&[path]);
                    }
                },
            );
        },
    );

    let compress = row()
        .key("import-compress")
        .role("checkbox")
        .label("Compress GIFs")
        .checked(state.import_compress)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .gap(8.0)
        .center_y()
        .on_press(|state: &mut AppState| state.import_compress = !state.import_compress)
        .child(
            el().size(16.0, 16.0)
                .radius(3.0)
                .border(1.0, colors.border)
                .fill(if state.import_compress {
                    colors.accent
                } else {
                    colors.surface
                }),
        )
        .child(text("Compress GIFs").font(type_::BODY).color(colors.text));

    let start = button("import-start", "Import", colors)
        .on_press(|state: &mut AppState| state.start_import());

    let (done, total) = state.import_progress.unwrap_or((0, 0));
    let fraction = if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    };
    let progress = row()
        .key("import-progress-row")
        .gap(8.0)
        .center_y()
        .child(
            el().key("import-progress")
                .w(180.0)
                .h(6.0)
                .radius(3.0)
                .fill(colors.surface)
                .child(
                    el().h(6.0)
                        .w(180.0 * fraction)
                        .radius(3.0)
                        .fill(colors.accent),
                ),
        )
        .child(
            text(if state.import_progress.is_some() {
                format!("{done} / {total}")
            } else {
                String::new()
            })
            .key("import-progress-text")
            .font(type_::LABEL)
            .color(colors.muted),
        );

    let mut controls = row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(choose)
        .child(compress);
    if state.import_skipped > 0 {
        controls = controls.child(
            text(format!("{} skipped", state.import_skipped))
                .key("import-skipped")
                .font(type_::LABEL)
                .color(colors.danger),
        );
    }
    controls = controls.child(el().grow(1.0)).child(start).child(progress);

    col()
        .key("import")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(text("Import files").font(type_::SECTION).color(colors.text))
        .child(drop)
        .child(controls)
        .child(previews(state, colors, scale))
}

fn previews(state: &AppState, colors: Palette, scale: f32) -> El {
    let files = &state.import_files;
    let visible = media::window(
        state.import_viewport_h,
        state.import_scroll_y,
        files.len(),
        PREVIEW_HEIGHT,
    );

    let mut rows =
        col()
            .key("import-rows")
            .w_full()
            .on_layout(|state: &mut AppState, rect: [f32; 4]| {
                state.import_scroll_y = (state.import_top - rect[1]).max(0.0);
            });

    if files.is_empty() {
        rows = rows.child(
            text("No files selected")
                .font(type_::BODY)
                .color(colors.muted)
                .padding(8.0),
        );
    } else {
        for (index, path) in files.iter().enumerate() {
            let image = state
                .media
                .as_ref()
                .filter(|_| visible.contains(&index))
                .map(|media| media.local_image(path, scale));
            rows = rows.child(preview_row(index, path, image, colors));
        }
    }

    col()
        .key("import-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_layout(|state: &mut AppState, rect: [f32; 4]| {
            state.import_viewport_h = rect[3];
            state.import_top = rect[1];
        })
        .child(rows)
}

fn preview_row(index: usize, path: &Path, image: Option<rune::Image>, colors: Palette) -> El {
    let thumbnail = match image {
        Some(image) if image.error().is_none() => {
            let (width, height) = match image.size() {
                Some([source_w, source_h]) => {
                    grid::fit(source_w, source_h, PREVIEW_IMAGE, PREVIEW_IMAGE)
                }
                None => (PREVIEW_IMAGE, PREVIEW_IMAGE),
            };
            el().key(format!("preview-{index}-image"))
                .size(width, height)
                .pixels_fit(image.pixels(), SurfaceFit::Fill)
        }
        _ => el()
            .size(PREVIEW_IMAGE, PREVIEW_IMAGE)
            .radius(4.0)
            .fill(colors.surface),
    };

    row()
        .key(format!("preview-{index}"))
        .w_full()
        .h(PREVIEW_HEIGHT)
        .gap(12.0)
        .center_y()
        .padding(6.0)
        .child(thumbnail)
        .child(
            text(
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string()),
            )
            .font(type_::BODY)
            .color(colors.text)
            .truncate(),
        )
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

fn button(key: &str, label: &str, colors: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .padding(10.0)
        .radius(6.0)
        .fill(colors.surface)
        .child(text(label).font(type_::BODY).color(colors.text))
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
