//! Responsive results grid: fixed 250×190 cells, 6 px gutters, 8 px padding.
//!
//! A cell paints its media through [`crate::ui::media::Media`], which decodes local files and
//! fetches remote thumbnails only for the visible window. When the file is missing, still
//! decoding, or undecodable, the cell falls back to its title text.

use rune::tok::type_;
use rune::{
    Cursor, El, Image, LoopSpec, ScrollSpec, Shape, SurfaceFit, canvas_with, col, el, row, text,
};

use crate::app::AppState;
use crate::klipy::GifResult;
use crate::theme::Palette;
use crate::ui::media;

pub const CELL_WIDTH: f32 = 250.0;
pub const CELL_HEIGHT: f32 = 190.0;
pub const GUTTER: f32 = 6.0;
pub const PADDING: f32 = 8.0;
pub const TITLE_HEIGHT: f32 = 18.0;
pub const IMAGE_GAP: f32 = 4.0;

/// The point size used for every grid image handle, so a test can request the same decode.
pub const IMAGE_POINT_SIZE: f32 = CELL_WIDTH;

/// The loading spinner's box, stroke and segment count.
pub const SPINNER_SIZE: f32 = 32.0;
pub const SPINNER_STROKE: f32 = 3.0;
pub const SPINNER_SEGMENTS: u32 = 24;
/// Seconds per spinner turn.
pub const SPINNER_PERIOD: f64 = 0.9;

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

/// The key of the loading spinner shown while a cell's media is on its way. Prefixed so it is
/// never mistaken for the cell itself by the `cell-` test filters.
pub fn spinner_key(item: &GifResult) -> String {
    format!("spinner-{}", cell_key(item))
}

pub fn view(state: &AppState, colors: Palette, empty: &str, scale: f32) -> El {
    let items = state.visible_items();
    let columns = columns(state.grid_width);
    let rows = items.len().div_ceil(columns);
    let visible_rows = media::window(
        state.grid_viewport_h,
        state.scroll_y,
        rows,
        media::row_height(),
    );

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
            state.scroll_y = (state.grid_top - rect[1]).max(0.0);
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
            let on_screen = visible_rows.contains(&(index / columns));
            let image = state
                .media
                .as_ref()
                .filter(|_| on_screen)
                .and_then(|media| media.image(item, scale, index == state.selected));
            let pending = on_screen
                && state
                    .media
                    .as_ref()
                    .is_some_and(|media| media.is_pending(item));
            let armed = state.delete_armed.as_ref().is_some_and(|arm| {
                index == state.selected && arm.id == item.id && Some(arm.kind) == item.kind
            });
            let mut child = cell(
                item,
                index,
                index == state.selected,
                armed,
                colors,
                image,
                pending,
            );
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
        .on_layout(|state: &mut AppState, rect: [f32; 4]| {
            state.grid_viewport_h = rect[3];
            state.grid_top = rect[1];
        })
        .child(cells)
}

fn cell(
    item: &GifResult,
    index: usize,
    selected: bool,
    armed: bool,
    colors: Palette,
    image: Option<Image>,
    pending: bool,
) -> El {
    let content = match image {
        Some(image) if image.error().is_none() => {
            let media = if image.is_ready() {
                let (width, height) = image_box();
                el().key(format!("{}-image", cell_key(item)))
                    .size(width, height)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
            } else {
                spinner(item, colors)
            };
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(media)
                .child(cell_title(item, colors))
        }
        None if pending => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(spinner(item, colors))
            .child(cell_title(item, colors)),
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
        .border(
            if selected || armed { 2.0 } else { 0.0 },
            if armed { colors.danger } else { colors.accent },
        )
        .on_press(move |state: &mut AppState| {
            state.selected = index;
            state.delete_armed = None;
            state.status = None;
        })
        .on_key(crate::app::on_key)
        .child(content)
}

fn cell_title(item: &GifResult, colors: Palette) -> El {
    text(item.title.clone())
        .font(type_::LABEL)
        .color(colors.text)
        .truncate()
}

/// A semi-circle spinner, turning forever on Rune's render clock. `LoopSpec::rotation` is the
/// only looping rotation at the pin (`rotate_motion` takes a one-shot `Anim`), and the renderer
/// stops it when its cell is off-screen.
fn spinner(item: &GifResult, colors: Palette) -> El {
    canvas_with(move |size: [f32; 2], _scale: f32| {
        Shape::new().stroke(spinner_points(size), SPINNER_STROKE, colors.accent)
    })
    .key(spinner_key(item))
    .role("progressbar")
    .label("Loading")
    .size(SPINNER_SIZE, SPINNER_SIZE)
    .looping(LoopSpec::rotation(SPINNER_PERIOD))
}

/// The spinner arc's polyline in its own box: a semi-circle from 3 o'clock to 9 o'clock.
pub fn spinner_points([width, height]: [f32; 2]) -> Vec<[f32; 2]> {
    let centre = [width / 2.0, height / 2.0];
    let radius = (width.min(height) - SPINNER_STROKE) / 2.0;
    (0..=SPINNER_SEGMENTS)
        .map(|segment| {
            let turn = std::f32::consts::PI * segment as f32 / SPINNER_SEGMENTS as f32;
            [
                centre[0] + radius * turn.cos(),
                centre[1] + radius * turn.sin(),
            ]
        })
        .collect()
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
pub fn fit(source_w: u32, source_h: u32, max_w: f32, max_h: f32) -> (f32, f32) {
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

    #[test]
    fn the_spinner_draws_a_semicircle_inside_its_box() {
        let size = [SPINNER_SIZE, SPINNER_SIZE];
        let points = spinner_points(size);
        assert_eq!(points.len(), SPINNER_SEGMENTS as usize + 1);

        let centre = [size[0] / 2.0, size[1] / 2.0];
        let radius = (size[0].min(size[1]) - SPINNER_STROKE) / 2.0;
        let first = points[0];
        let last = *points.last().expect("points");
        assert!(
            (first[0] - (centre[0] + radius)).abs() < 0.01,
            "starts at 3 o'clock: {first:?}"
        );
        assert!((first[1] - centre[1]).abs() < 0.01, "{first:?}");
        assert!(
            (last[0] - (centre[0] - radius)).abs() < 0.01,
            "ends at 9 o'clock: {last:?}"
        );
        assert!((last[1] - centre[1]).abs() < 0.01, "{last:?}");
        for point in &points {
            assert!(
                point[0] >= 0.0 && point[0] <= size[0],
                "inside the box: {point:?}"
            );
            assert!(
                point[1] >= 0.0 && point[1] <= size[1],
                "inside the box: {point:?}"
            );
        }
    }
}
