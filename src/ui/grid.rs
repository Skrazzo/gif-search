//! Responsive results grid: fixed 250×190 cells, 6 px gutters, 8 px padding.

use rune::tok::type_;
use rune::{Cursor, El, ScrollSpec, col, el, row, text};

use crate::app::AppState;
use crate::klipy::GifResult;
use crate::theme::Palette;

pub const CELL_WIDTH: f32 = 250.0;
pub const CELL_HEIGHT: f32 = 190.0;
pub const GUTTER: f32 = 6.0;
pub const PADDING: f32 = 8.0;

/// Complete columns that fit in `width`: `max(1, floor((width + gutter) / (cell + gutter)))`.
pub fn columns(width: f32) -> usize {
    (((width + GUTTER) / (CELL_WIDTH + GUTTER)).floor() as usize).max(1)
}

pub fn view(items: &[&GifResult], selected: usize, colors: Palette, empty: &str) -> El {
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
            let mut child = cell(item, index, index == selected, colors);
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

fn cell(item: &GifResult, index: usize, selected: bool, colors: Palette) -> El {
    el().key(format!("cell-{}", item.id))
        .role("option")
        .label(item.title.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(CELL_WIDTH, CELL_HEIGHT)
        .radius(6.0)
        .padding(8.0)
        .fill(colors.surface)
        .border(if selected { 2.0 } else { 0.0 }, colors.accent)
        .on_press(move |state: &mut AppState| state.selected = index)
        .child(
            text(item.title.clone())
                .font(type_::BODY)
                .color(colors.text)
                .wrap(),
        )
}
