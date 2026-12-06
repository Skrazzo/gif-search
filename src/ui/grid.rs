//! Responsive results grid: square cells that stretch to fill the row, 8 px gutters.
//!
//! A cell is a `surface` box holding the media and a caption line under it (name, file size; the
//! size is `accent` instead of `muted` for a library entry with `compression_failed`).
//! The box paints its media through [`crate::ui::media::Media`], which decodes local files and
//! fetches remote thumbnails only for the visible window; the box stays empty when the file is
//! missing or undecodable, and the caption still names it.

use rune::tok::type_;
use rune::{Cursor, El, Image, ScrollSpec, SurfaceFit, col, el, row, text};

use crate::app::{AppState, Mode};
use crate::klipy::GifResult;
use crate::theme::{Palette, RADIUS};
use crate::ui::media;

pub const GUTTER: f32 = 8.0;
/// The grid's left and right inset from the window edge, shared with the header.
pub const INSET: f32 = 16.0;
/// The gap between the header divider and the first row.
pub const TOP: f32 = 8.0;
/// The box's inner padding around the media.
pub const BOX_PADDING: f32 = 4.0;
/// The caption line under the box, and the gap between them.
pub const CAPTION_HEIGHT: f32 = 18.0;
pub const CAPTION_GAP: f32 = 4.0;
/// A remote (Klipy) cell renders at this opacity; library cells stay fully opaque.
pub const REMOTE_OPACITY: f32 = 0.85;
/// The selection ring's width. It is drawn outside the box, so it never covers the padding.
pub const RING: f32 = 2.0;

/// Complete columns of at least `min_side` that fit in a grid `width` wide (its insets
/// included).
pub fn columns(width: f32, min_side: u32) -> usize {
    (((width - 2.0 * INSET + GUTTER) / (min_side.max(1) as f32 + GUTTER)).floor() as usize).max(1)
}

/// A cell box's side: the row split equally between [`columns`], minus the gutters.
pub fn side(width: f32, min_side: u32) -> f32 {
    let columns = columns(width, min_side) as f32;
    ((width - 2.0 * INSET - (columns - 1.0) * GUTTER) / columns).max(1.0)
}

/// The square the media is drawn in (and decoded at) inside a box of [`side`].
pub fn image_side(width: f32, min_side: u32) -> f32 {
    inner(side(width, min_side))
}

/// The media square inside a box `side` wide.
fn inner(side: f32) -> f32 {
    (side - 2.0 * BOX_PADDING).max(1.0)
}

/// A file size as the caption shows it: `412 KB` below 1 MB, `1.2 MB` from there up (1024-based).
pub fn file_size(bytes: u64) -> String {
    let kb = (bytes as f64 / 1024.0).round();
    if kb < 1024.0 {
        format!("{kb} KB")
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The stable cell key. Library variants of one id need distinct keys, so a known local kind
/// is appended (`cell-cat-gif`, `cell-cat-webp`); search results keep `cell-<id>`.
pub fn cell_key(item: &GifResult) -> String {
    match item.kind {
        Some(kind) => format!("cell-{}-{}", item.id, kind.extension()),
        None => format!("cell-{}", item.id),
    }
}

/// The key of a cell's box, the part that carries the media and the selection border.
pub fn box_key(item: &GifResult) -> String {
    format!("box-{}", cell_key(item))
}

/// The key of the selection (or delete-armed) ring around a cell's box.
pub fn ring_key(item: &GifResult) -> String {
    format!("ring-{}", cell_key(item))
}

/// The key of the `Loading...` text shown while a cell's media is on its way. Prefixed so it is
/// never mistaken for the cell itself by the `cell-` test filters.
pub fn loading_key(item: &GifResult) -> String {
    format!("loading-{}", cell_key(item))
}

/// The scroll viewport's key for the grid `mode` shows: the import screen's queue or the
/// home/search results. Distinct keys keep Rune from carrying one grid's scroll into the other.
pub fn viewport_key(mode: Mode) -> &'static str {
    if mode == Mode::Import {
        "import-grid"
    } else {
        "grid"
    }
}

/// The grid of [`AppState::visible_items`] for the current mode: home, search or import.
pub fn view(state: &AppState, colors: Palette, empty: &str, scale: f32) -> El {
    let key = viewport_key(state.mode);
    let items = state.visible_items();
    let min_side = state.config.grid_min_side;
    let columns = columns(state.grid_width, min_side);
    let rows = items.len().div_ceil(columns);
    let visible_rows = media::window(
        state.grid_viewport_h,
        state.scroll_y,
        rows,
        media::row_height(state.grid_width, min_side),
    );
    let side = side(state.grid_width, min_side);
    let image_side = image_side(state.grid_width, min_side);

    let mut cells = col()
        .key(format!("{key}-cells"))
        .role("listbox")
        .label("Gifs")
        .w_full()
        .gap(GUTTER)
        .px(INSET)
        .pt(TOP)
        .pb(GUTTER)
        .on_layout(|state: &mut AppState, rect: [f32; 4]| {
            state.grid_width = rect[2];
            state.scroll_y = (state.grid_top - rect[1]).max(0.0);
        });

    if items.is_empty() {
        cells = cells.child(
            text(empty.to_string())
                .font(type_::BODY)
                .color(colors.muted),
        );
    } else {
        // Only rows near the viewport (and the selection's, so it can scroll back into view)
        // are built; spacers hold the height of the rest. A margin of one window each way
        // keeps a fast scroll from showing a blank strip before the next view.
        let margin = visible_rows.len();
        let built = visible_rows.start.saturating_sub(margin)..(visible_rows.end + margin);
        let selected_row = state.selected / columns;
        let row_h = media::row_height(state.grid_width, min_side);
        let spacer = |start, count: usize| {
            el().key(format!("{key}-spacer-{start}"))
                .w_full()
                .h(count as f32 * row_h - GUTTER)
        };
        let mut skipped = 0;
        for (row_index, items_in_row) in items.chunks(columns).enumerate() {
            if !built.contains(&row_index) && row_index != selected_row {
                skipped += 1;
                continue;
            }
            if skipped > 0 {
                cells = cells.child(spacer(row_index - skipped, skipped));
                skipped = 0;
            }
            let on_screen = visible_rows.contains(&row_index);
            let mut cells_in_row = row()
                .key(format!("{key}-row-{row_index}"))
                .w_full()
                .gap(GUTTER);
            for (offset, item) in items_in_row.iter().enumerate() {
                let index = row_index * columns + offset;
                let image = state
                    .media
                    .as_ref()
                    .filter(|_| on_screen)
                    .and_then(|media| {
                        media.image(item, image_side, scale, index == state.selected)
                    });
                let pending = on_screen
                    && state
                        .media
                        .as_ref()
                        .is_some_and(|media| media.is_pending(item));
                let armed = state.delete_armed.as_ref().is_some_and(|arm| {
                    index == state.selected && arm.id == item.id && Some(arm.kind) == item.kind
                });
                let border = (index == state.selected || armed).then_some(if armed {
                    colors.danger
                } else {
                    colors.accent
                });
                let mut child = cell(item, side, border, colors, image, pending).on_press(
                    move |state: &mut AppState| {
                        state.selected = index;
                        state.delete_armed = None;
                        state.status = None;
                    },
                );
                if index + 1 == items.len() {
                    child =
                        child.on_visible(|state: &mut AppState, visible, _tx: &mut rune::Tx| {
                            if visible {
                                state.request_next_page();
                            }
                        });
                }
                cells_in_row = cells_in_row.child(child);
            }
            cells = cells.child(cells_in_row);
        }
        if skipped > 0 {
            cells = cells.child(spacer(rows - skipped, skipped));
        }
    }

    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .focusable(true)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_layout(|state: &mut AppState, rect: [f32; 4]| {
            state.grid_viewport_h = rect[3];
            state.grid_top = rect[1];
        })
        .child(cells)
}

/// One grid cell, `side` wide: a `surface` box with the media (or `Loading...` while it is on
/// its way) and the caption under it. `border` is the selection or danger colour, drawn as a ring
/// just outside the box only. Any grid in the app builds its cells here and adds its own press handler.
pub fn cell(
    item: &GifResult,
    side: f32,
    border: Option<rune::Color>,
    colors: Palette,
    image: Option<Image>,
    pending: bool,
) -> El {
    let image_side = inner(side);
    let media = match image {
        Some(image) if image.error().is_none() && image.is_ready() => Some(
            el().key(format!("{}-image", cell_key(item)))
                .size(image_side, image_side)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        ),
        Some(image) if image.error().is_none() => Some(loading(item, colors)),
        None if pending => Some(loading(item, colors)),
        _ => None,
    };

    let mut media_box = col()
        .key(box_key(item))
        .size(side, side)
        .center()
        .radius(RADIUS)
        .padding(BOX_PADDING)
        .fill(colors.surface);
    if let Some(media) = media {
        media_box = media_box.child(media);
    }
    // A `border` paints inside the box and would eat into the padding, so the ring sits outside.
    if let Some(color) = border {
        media_box = media_box.child(
            el().key(ring_key(item))
                .absolute(-RING, -RING)
                .size(side + 2.0 * RING, side + 2.0 * RING)
                .radius(RADIUS + RING)
                .border(RING, color),
        );
    }

    let mut caption = row().w(side).h(CAPTION_HEIGHT).gap(8.0).center_y().child(
        text(item.title.clone())
            .key(format!("name-{}", cell_key(item)))
            .font(type_::LABEL)
            .color(colors.text)
            .grow(1.0)
            .truncate(),
    );
    if let Some(bytes) = item.copy.size {
        caption = caption.child(
            text(file_size(bytes))
                .key(format!("size-{}", cell_key(item)))
                .font(type_::LABEL)
                .color(if item.compression_failed {
                    colors.accent
                } else {
                    colors.muted
                }),
        );
    }

    col()
        .key(cell_key(item))
        .role("option")
        .label(item.title.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .gap(CAPTION_GAP)
        .on_key(crate::app::on_key)
        .opacity(if item.file.is_none() {
            REMOTE_OPACITY
        } else {
            1.0
        })
        .child(media_box)
        .child(caption)
}

/// The text a cell shows while its media is on its way.
fn loading(item: &GifResult, colors: Palette) -> El {
    text("Loading...")
        .key(loading_key(item))
        .role("progressbar")
        .label("Loading")
        .font(type_::LABEL)
        .color(colors.muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exhaustive over every half-point width up to 8000: the column count is the most complete
    /// columns of at least the configured minimum that fit, and the cells fill the row exactly.
    #[test]
    fn columns_are_maximal_and_cells_fill_the_row_at_every_width() {
        let min_side = crate::config::DEFAULT_GRID_MIN_SIDE;
        for half_points in 0..=16_000u32 {
            let width = half_points as f32 / 2.0;
            let count = columns(width, min_side);
            let fits = |n: usize| {
                2.0 * INSET + n as f32 * min_side as f32 + (n - 1) as f32 * GUTTER <= width
            };
            assert!(count >= 1, "{width}");
            assert!(!fits(count + 1), "{width}: {} columns would fit", count + 1);
            if fits(1) {
                assert!(fits(count), "{width}: {count} columns do not fit");
                let filled = 2.0 * INSET
                    + count as f32 * side(width, min_side)
                    + (count - 1) as f32 * GUTTER;
                assert!(
                    (filled - width).abs() < 0.01,
                    "{width}: the row fills {filled}"
                );
            }
            assert!(image_side(width, min_side) >= 1.0, "{width}");
        }
    }

    #[test]
    fn file_sizes_read_kb_below_one_mb_and_mb_from_there_up() {
        assert_eq!(file_size(412 * 1024), "412 KB");
        assert_eq!(file_size(1023 * 1024), "1023 KB");
        assert_eq!(file_size(1024 * 1024), "1.0 MB");
        assert_eq!(
            file_size(1024 * 1024 - 1),
            "1.0 MB",
            "rounds up to a whole MB"
        );
        assert_eq!(file_size(1_258_291), "1.2 MB", "1024-based: 1.2 MiB");
        assert_eq!(file_size(1_200_000), "1.1 MB", "not 1000-based");
    }
}
