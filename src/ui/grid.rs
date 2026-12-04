//! Responsive results grid: fixed 250×190 cells, 6 px gutters, 8 px padding.
//!
//! A cell paints its media with Rune's `ImageCache` (which decodes GIF/WebP/APNG frames on a
//! worker and only advances an animation while the element is drawn). When the file is
//! missing, still decoding, or undecodable, the cell falls back to its title text.

use std::path::Path;

use rune::tok::type_;
use rune::{Cursor, El, Image, ImageCache, ScrollSpec, SurfaceFit, col, el, row, text};

use crate::app::AppState;
use crate::klipy::GifResult;
use crate::theme::Palette;

pub const CELL_WIDTH: f32 = 250.0;
pub const CELL_HEIGHT: f32 = 190.0;
pub const GUTTER: f32 = 6.0;
pub const PADDING: f32 = 8.0;
pub const TITLE_HEIGHT: f32 = 18.0;
pub const IMAGE_GAP: f32 = 4.0;

/// The point size used for every grid image handle, so a test can request the same decode.
pub const IMAGE_POINT_SIZE: f32 = CELL_WIDTH;

/// The largest image box inside a cell, after padding and the title line.
pub fn image_box() -> (f32, f32) {
    (
        CELL_WIDTH - 2.0 * PADDING,
        CELL_HEIGHT - 2.0 * PADDING - TITLE_HEIGHT - IMAGE_GAP,
    )
}

/// Complete columns that fit in `width`: `max(1, floor((width + gutter) / (cell + gutter)))`.
pub fn columns(width: f32) -> usize {
    (((width + GUTTER) / (CELL_WIDTH + GUTTER)).floor() as usize).max(1)
}

/// The stable cell key. Library variants of one id need distinct keys, so a known local kind
/// is appended (`cell-cat-gif`, `cell-cat-webp`); search results keep `cell-<id>`.
pub fn cell_key(item: &GifResult) -> String {
    match item.kind {
        Some(kind) => format!("cell-{}-{}", item.id, kind.extension()),
        None => format!("cell-{}", item.id),
    }
}

/// The decoded handle the grid uses for a local file. Tests call this with the same scale to
/// wait for the exact decode the view requested.
pub fn local_image(cache: &ImageCache, path: &Path, scale: f32) -> Image {
    cache.file(path, IMAGE_POINT_SIZE, scale)
}

pub fn view(
    items: &[&GifResult],
    selected: usize,
    colors: Palette,
    empty: &str,
    images: Option<&ImageCache>,
    scale: f32,
) -> El {
    let mut cells = row()
        .key("grid-cells")
        .role("listbox")
        .label("Gifs")
        .w_full()
        .flex_wrap()
        .gap(GUTTER)
        .padding(PADDING)
        .on_layout(|state: &mut AppState, rect: [f32; 4]| {
            state.grid_width = rect[2];
        });

    if items.is_empty() {
        cells = cells.child(
            text(empty.to_string())
                .font(type_::BODY)
                .color(colors.muted)
                .padding(4.0),
        );
    } else {
        for (index, item) in items.iter().enumerate() {
            let mut child = cell(item, index, index == selected, colors, images, scale);
            if index + 1 == items.len() {
                child = child.on_visible(|state: &mut AppState, visible, _tx: &mut rune::Tx| {
                    if visible {
                        state.request_next_page();
                    }
                });
            }
            cells = cells.child(child);
        }
    }

    col()
        .key("grid")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .focusable(true)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(cells)
}

fn cell(
    item: &GifResult,
    index: usize,
    selected: bool,
    colors: Palette,
    images: Option<&ImageCache>,
    scale: f32,
) -> El {
    let image = images.and_then(|cache| match (&item.file, &item.thumb_bytes) {
        (Some(path), _) => Some(local_image(cache, path, scale)),
        // Native Rune cannot fetch URLs; the app downloads search thumbnails first.
        (None, Some(bytes)) => Some(cache.load(bytes.clone())),
        _ => None,
    });

    let content = match image {
        // Keep the (possibly still pending) image element in the tree: its Pixels keep the
        // cache's decode alive, and the cache waker repaints this cell when frames land.
        Some(image) if image.error().is_none() => {
            let (max_w, max_h) = image_box();
            let (width, height) = match image.size() {
                Some([source_w, source_h]) => fit(source_w, source_h, max_w, max_h),
                None => (max_w, max_h),
            };
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(
                    el().key(format!("{}-image", cell_key(item)))
                        .size(width, height)
                        .pixels_fit(image.pixels(), SurfaceFit::Fill),
                )
                .child(
                    text(item.title.clone())
                        .font(type_::LABEL)
                        .color(colors.text)
                        .truncate(),
                )
        }
        _ => fallback(item, colors),
    };

    el().key(cell_key(item))
        .role("option")
        .label(item.title.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(CELL_WIDTH, CELL_HEIGHT)
        .radius(6.0)
        .padding(PADDING)
        .fill(colors.surface)
        .border(if selected { 2.0 } else { 0.0 }, colors.accent)
        .on_press(move |state: &mut AppState| state.selected = index)
        .on_key(crate::app::on_key)
        .child(content)
}

fn fallback(item: &GifResult, colors: Palette) -> El {
    col().w_full().h_full().center().child(
        text(item.title.clone())
            .font(type_::BODY)
            .color(colors.text)
            .wrap(),
    )
}

/// Scales `source` to fit inside `max` while keeping its aspect ratio.
fn fit(source_w: u32, source_h: u32, max_w: f32, max_h: f32) -> (f32, f32) {
    if source_w == 0 || source_h == 0 {
        return (1.0, 1.0);
    }
    let scale = (max_w / source_w as f32).min(max_h / source_h as f32);
    (
        (source_w as f32 * scale).max(1.0),
        (source_h as f32 * scale).max(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rejects_zero_dimensions() {
        assert_eq!(fit(0, 10, 100.0, 100.0), (1.0, 1.0));
        assert_eq!(fit(10, 0, 100.0, 100.0), (1.0, 1.0));
        assert_eq!(fit(0, 0, 100.0, 100.0), (1.0, 1.0));
    }

    #[test]
    fn image_box_keeps_padding_and_the_title_line() {
        let (width, height) = image_box();
        assert_eq!(width, CELL_WIDTH - 2.0 * PADDING);
        assert_eq!(
            height,
            CELL_HEIGHT - 2.0 * PADDING - TITLE_HEIGHT - IMAGE_GAP
        );
    }
}
