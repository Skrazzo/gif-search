//! Media window: only the visible grid rows decode or fetch, on both screens.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod common;

use common::{fixture, image_side, render};
use gif_search::app::{self, AppState, view};
use gif_search::config::DEFAULT_GRID_MIN_SIDE;
use gif_search::keybinds::Action;
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::Library;
use gif_search::ui::media::BYTES_CACHE_ENTRIES;
use gif_search::ui::{grid, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit, Tx};

#[derive(Default)]
struct FakeSource {
    downloads: RefCell<Vec<String>>,
    failing: RefCell<bool>,
    /// The thumbnail bytes for a URL; unset downloads a few junk bytes.
    thumbnail: Option<fn(&str) -> Vec<u8>>,
}

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.downloads.borrow_mut().push(url.to_string());
        if *self.failing.borrow() {
            Err(KlipyError::message("thumbnail unavailable"))
        } else {
            Ok(self
                .thumbnail
                .map_or_else(|| vec![1, 2, 3], |make| make(url)))
        }
    }
}

/// A config and a library of `count` distinct GIFs in `dir`.
fn library_dir(dir: &Path, count: usize) -> PathBuf {
    let library_dir = dir.join("library");
    fs::create_dir_all(&library_dir).unwrap();
    for index in 0..count {
        fs::copy(
            fixture("square.gif"),
            library_dir.join(format!("g{index:03}.gif")),
        )
        .unwrap();
    }
    library_dir
}

fn start(dir: &Path, source: Rc<dyn GifSource>) -> AppState {
    let library = Library::open(dir.join("library")).unwrap();
    common::start(dir, library, source, None)
}

/// The item indices the media window admits right now.
fn window_items(state: &AppState) -> Vec<usize> {
    let items = state.visible_items();
    let columns = grid::columns(state.grid_width, state.config.grid_min_side);
    let rows = items.len().div_ceil(columns);
    let visible = media::window(
        state.grid_viewport_h,
        state.scroll_y,
        rows,
        media::row_height(state.grid_width, state.config.grid_min_side),
    );
    let mut indices: Vec<usize> = visible
        .flat_map(|row| (0..columns).map(move |column| row * columns + column))
        .filter(|index| *index < items.len())
        .collect();
    indices.sort();
    indices
}

fn requested_paths(state: &AppState) -> Vec<String> {
    state
        .media
        .as_ref()
        .expect("media")
        .requested()
        .into_iter()
        .filter_map(|key| key.strip_prefix("file:").map(str::to_string))
        .collect()
}

fn item_path(state: &AppState, index: usize) -> String {
    state.items[index]
        .file
        .as_ref()
        .unwrap()
        .display()
        .to_string()
}

#[test]
fn a_large_library_decodes_only_the_visible_window() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let runtime = render(start(dir.path(), source));

    let state = &runtime.state;
    let columns = grid::columns(state.grid_width, state.config.grid_min_side);
    let rows_below_fold = (state.grid_viewport_h
        / media::row_height(state.grid_width, state.config.grid_min_side))
    .ceil() as usize
        + 1;
    let window_len = (rows_below_fold * columns).min(state.items.len());
    assert!(
        window_len < state.items.len(),
        "the window is smaller than the library: {window_len} vs {}",
        state.items.len()
    );

    let requested = requested_paths(state);
    let mut expected: Vec<String> = (0..window_len)
        .map(|index| item_path(state, index))
        .collect();
    expected.sort();
    assert_eq!(requested, expected, "only window items ask for media");

    let off_screen = state.items.len() - 1;
    assert!(
        !requested.contains(&item_path(state, off_screen)),
        "an off-screen item never requests an image"
    );

    let window = window_items(state);
    for (index, item) in state.items.iter().enumerate() {
        if !window.contains(&index) {
            assert!(
                runtime.find(&grid::loading_key(item)).is_none(),
                "off-screen cell {index} shows no Loading..."
            );
        }
    }
}

fn built_cells(runtime: &Runtime<AppState>) -> Vec<usize> {
    let keys: Vec<String> = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .collect();
    (0..runtime.state.items.len())
        .filter(|index| keys.contains(&grid::cell_key(&runtime.state.items[*index])))
        .collect()
}

#[test]
fn a_large_library_builds_cells_only_near_the_visible_rows() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let runtime = render(start(dir.path(), source));

    let built = built_cells(&runtime);
    for index in window_items(&runtime.state) {
        assert!(built.contains(&index), "window cell {index} is built");
    }
    assert!(
        built.len() < runtime.state.items.len() / 4,
        "only rows near the viewport are built, got {} of {}",
        built.len(),
        runtime.state.items.len()
    );
    assert!(
        !built.contains(&(runtime.state.items.len() - 1)),
        "the last cell is far off-screen and not built"
    );
}

#[test]
fn the_selection_scrolls_back_into_view_after_the_grid_scrolled_far_away() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));
    let row_h = media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);

    runtime.update(|_, tx: &mut Tx| tx.scroll_to_instant("grid", 0.0, 30.0 * row_h));
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }
    assert!(
        runtime.state.scroll_y >= 20.0 * row_h,
        "the grid scrolled far down"
    );

    common::press(&mut runtime, Action::MoveDown, 0);
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }
    let selected = runtime.state.selected;
    assert_eq!(
        selected,
        grid::columns(runtime.state.grid_width, runtime.state.config.grid_min_side)
    );
    assert!(
        window_items(&runtime.state).contains(&selected),
        "the grid scrolled back to the selection, scroll_y {}",
        runtime.state.scroll_y
    );
}

#[test]
fn scrolling_one_row_admits_the_next_row_and_drops_the_first() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));

    let before = window_items(&runtime.state);
    let first = before[0];
    let first_key = format!("{}-image", grid::cell_key(&runtime.state.items[first]));
    assert!(runtime.find(&first_key).is_some(), "the first row paints");

    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant(
            "grid",
            0.0,
            media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
    });
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }

    let after = window_items(&runtime.state);
    assert!(runtime.state.scroll_y > 0.0, "the scroll offset is tracked");
    assert_eq!(
        after[0],
        before[0] + grid::columns(runtime.state.grid_width, runtime.state.config.grid_min_side)
    );
    assert!(
        !after.contains(&first),
        "the first row left the window: {after:?}"
    );
    assert!(
        runtime.find(&first_key).is_none(),
        "the first row's image element is gone"
    );
    let next_key = format!("{}-image", grid::cell_key(&runtime.state.items[after[0]]));
    assert!(runtime.find(&next_key).is_some(), "the next row now paints");
}

#[test]
fn scrolling_away_and_back_reuses_the_selected_cells_decode() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));
    settle(&mut runtime, |state| {
        state.media.as_ref().unwrap().decodes() >= 1
    });
    let before = runtime.state.media.as_ref().unwrap().decodes();
    assert_eq!(before, 1, "the selected cell decoded exactly once");
    let selected = runtime.state.selected;
    let path = item_path(&runtime.state, selected);

    // Scroll five rows past the selected cell, then back to the top.
    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant(
            "grid",
            0.0,
            5.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
    });
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }
    assert!(runtime.state.scroll_y > 0.0);
    assert!(
        !window_items(&runtime.state).contains(&selected),
        "the selected cell left the window"
    );

    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant("grid", 0.0, 0.0);
    });
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }
    assert!(
        window_items(&runtime.state).contains(&selected),
        "the selected cell is back in the window"
    );

    assert_eq!(
        runtime.state.media.as_ref().unwrap().decodes(),
        before,
        "scrolling back reuses the retained decode instead of decoding again"
    );
    assert!(requested_paths(&runtime.state).contains(&path));
}

#[test]
fn scrolled_away_animations_stop_and_idle_frames_do_not_commit() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));
    settle(&mut runtime, |state| {
        state.media.as_ref().unwrap().still_paths().len() > 1
    });

    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant(
            "grid",
            0.0,
            5.0 * media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
    });
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }
    assert!(
        !window_items(&runtime.state).contains(&runtime.state.selected),
        "the animated cell left the window"
    );

    // Let any still reads and their Loading... texts settle, then the clock must go idle.
    let mut idle = false;
    for _ in 0..500 {
        runtime.frame(1.0 / 60.0);
        if !runtime.animating {
            idle = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(idle, "an off-screen animation kept the frame clock busy");

    let commits = runtime.stats.commits;
    for _ in 0..30 {
        runtime.frame(1.0 / 60.0);
    }
    assert_eq!(
        runtime.stats.commits, commits,
        "idle frames do not rebuild the view"
    );
}

#[test]
fn a_failed_thumbnail_keeps_the_title_fallback_and_no_error() {
    let source = Rc::new(FakeSource::default());
    *source.failing.borrow_mut() = true;
    let item = GifResult {
        id: "a".to_string(),
        title: "A result".to_string(),
        thumb: gif_search::klipy::Media {
            url: "https://example.test/a-sm.gif".to_string(),
            ..Default::default()
        },
        ..GifResult::default()
    };
    let mut state = AppState {
        mode: gif_search::app::Mode::Search,
        query: TextEdit::new("cats"),
        search_query: "cats".to_string(),
        source: source.clone(),
        items: vec![item.clone()],
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    assert!(
        runtime.find(&grid::loading_key(&item)).is_some(),
        "a pending thumbnail shows Loading..."
    );
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(
        *source.downloads.borrow(),
        ["https://example.test/a-sm.gif"],
        "one lazy request, not retried after the failure"
    );
    assert_eq!(
        runtime.state.status, None,
        "a thumbnail failure is not a page error"
    );
    assert!(
        runtime.find("cell-a-image").is_none(),
        "the cell falls back to its title"
    );
    assert!(
        runtime.find(&grid::loading_key(&item)).is_none(),
        "a failed thumbnail shows no Loading..."
    );
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("A result")),
        "the title is still shown"
    );
}

fn search_state(source: Rc<FakeSource>, mut items: Vec<GifResult>) -> AppState {
    for (index, item) in items.iter_mut().enumerate() {
        item.thumb.url = format!("https://example.test/{index}-sm.gif");
    }
    AppState {
        mode: gif_search::app::Mode::Search,
        query: TextEdit::new("cats"),
        search_query: "cats".to_string(),
        items,
        source,
        ..AppState::default()
    }
}

fn result(index: usize) -> GifResult {
    GifResult {
        id: format!("r{index:02}"),
        title: format!("Result {index}"),
        ..GifResult::default()
    }
}

fn drain_thumbnails(runtime: &mut Runtime<AppState>, frames: usize) {
    for _ in 0..frames {
        runtime.frame(1.0 / 60.0);
    }
}

#[test]
fn a_fifty_result_page_downloads_only_the_visible_thumbnails() {
    let source = Rc::new(FakeSource::default());
    let items: Vec<GifResult> = (0..50).map(result).collect();
    let mut state = search_state(source.clone(), items);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    drain_thumbnails(&mut runtime, 60);

    let window = window_items(&runtime.state);
    assert!(window.len() < 50, "the window is smaller than the page");
    let downloads = source.downloads.borrow().clone();
    assert_eq!(
        downloads.len(),
        window.len(),
        "only the visible window downloads: {downloads:?}"
    );
    for index in &window {
        let url = format!("https://example.test/{index}-sm.gif");
        assert!(downloads.contains(&url), "{url} was in the window");
    }
}

#[test]
fn scrolling_the_search_grid_fetches_the_next_rows_thumbnails() {
    let source = Rc::new(FakeSource::default());
    let items: Vec<GifResult> = (0..50).map(result).collect();
    let mut state = search_state(source.clone(), items);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    drain_thumbnails(&mut runtime, 60);
    let before = source.downloads.borrow().len();

    runtime.update(|_, tx: &mut Tx| {
        tx.scroll_to_instant(
            "grid",
            0.0,
            media::row_height(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
    });
    drain_thumbnails(&mut runtime, 60);

    let after = window_items(&runtime.state);
    let downloads = source.downloads.borrow().clone();
    assert!(
        downloads.len() > before,
        "the next row's thumbnails arrived"
    );
    for index in &after {
        let url = format!("https://example.test/{index}-sm.gif");
        assert!(downloads.contains(&url), "{url} was admitted by the scroll");
    }
}

#[test]
fn typing_in_search_does_not_fetch_off_screen_thumbnails() {
    let source = Rc::new(FakeSource::default());
    let items: Vec<GifResult> = (0..50).map(result).collect();
    let mut state = search_state(source.clone(), items);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    drain_thumbnails(&mut runtime, 60);

    let window = window_items(&runtime.state);
    let downloads = source.downloads.borrow().clone();
    assert!(downloads.len() < 50);
    let last = 49;
    assert!(!window.contains(&last));
    assert!(
        !downloads.contains(&format!("https://example.test/{last}-sm.gif")),
        "an off-screen thumbnail is never fetched"
    );
    let event = KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    };
    runtime.key(event);
    drain_thumbnails(&mut runtime, 10);
    assert_eq!(source.downloads.borrow().len(), downloads.len());
}

/// A solid `side`×`side` RLE8 BMP: a few kilobytes that decode to `side²` RGBA pixels. The
/// colour comes from `url`, so every URL decodes separately (Rune shares identical bytes).
fn solid_bmp(url: &str, side: u32) -> Vec<u8> {
    let colour = url.bytes().fold(0u8, |sum, byte| sum.wrapping_add(byte));
    let mut pixels = Vec::new();
    for _ in 0..side {
        let mut left = side;
        while left > 0 {
            let run = left.min(255);
            pixels.extend([run as u8, 0]);
            left -= run;
        }
        pixels.extend([0, 0]); // end of row
    }
    pixels.extend([0, 1]); // end of bitmap
    let offset = 14 + 40 + 4;
    let mut bmp = b"BM".to_vec();
    bmp.extend((offset + pixels.len() as u32).to_le_bytes());
    bmp.extend([0; 4]);
    bmp.extend(offset.to_le_bytes());
    bmp.extend(40u32.to_le_bytes());
    bmp.extend((side as i32).to_le_bytes());
    bmp.extend((side as i32).to_le_bytes());
    bmp.extend(1u16.to_le_bytes()); // planes
    bmp.extend(8u16.to_le_bytes()); // bits per pixel
    bmp.extend(1u32.to_le_bytes()); // BI_RLE8
    bmp.extend((pixels.len() as u32).to_le_bytes());
    bmp.extend([0; 8]); // pixels per metre
    bmp.extend(1u32.to_le_bytes()); // palette colours
    bmp.extend([0; 4]);
    bmp.extend([colour, colour, colour, 0]);
    bmp.extend(pixels);
    bmp
}

#[test]
fn a_screen_needing_more_than_the_decode_budget_settles() {
    // Two thumbnails of 4096² pixels need 64 MiB each before mips, so together they exceed
    // the budget; the setup checks that below. Thumbnails decode at cell size, so the scale
    // makes the cell 4096 pixels wide.
    let scale = 4096.0 / image_side();
    let source = Rc::new(FakeSource {
        thumbnail: Some(|url| solid_bmp(url, 4096)),
        ..FakeSource::default()
    });
    let items: Vec<GifResult> = (0..2).map(result).collect();
    let mut state = search_state(source.clone(), items);
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, scale));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let frames = |runtime: &mut Runtime<AppState>, count: usize| {
        for _ in 0..count {
            runtime.frame(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let painted = |runtime: &Runtime<AppState>| {
        (runtime.state.items.iter()).all(|item| {
            runtime
                .find(&format!("{}-image", grid::cell_key(item)))
                .is_some()
        })
    };
    // Wait for both decodes; before the fix they never paint together, so this only times out.
    for _ in 0..500 {
        if painted(&runtime) {
            break;
        }
        frames(&mut runtime, 1);
    }
    assert_eq!(
        source.downloads.borrow().len(),
        2,
        "both thumbnails downloaded"
    );

    let before = runtime.state.media.as_ref().unwrap().decodes();
    frames(&mut runtime, 60);
    assert_eq!(
        runtime.state.media.as_ref().unwrap().decodes(),
        before,
        "the visible decodes are kept, not evicted and decoded again every frame"
    );
    assert_eq!(before, 2, "each visible thumbnail decoded once");
    assert!(painted(&runtime), "both thumbnails paint");

    let media = runtime.state.media.as_ref().unwrap();
    let images: Vec<rune::Image> = (runtime.state.items.iter())
        .map(|item| {
            media
                .image(item, image_side(), scale, false)
                .expect("a downloaded thumbnail")
        })
        .collect();
    assert_ne!(
        images[0].id(),
        images[1].id(),
        "each thumbnail is its own decode"
    );
    let retained: usize = images.iter().map(rune::Image::decoded_bytes).sum();
    assert!(
        retained > media::DECODE_BUDGET_BYTES,
        "the visible decodes ({retained} bytes) exceed the budget"
    );
}

fn settle(runtime: &mut Runtime<AppState>, done: impl Fn(&AppState) -> bool) {
    for _ in 0..500 {
        if done(&runtime.state) {
            return;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the grid never settled");
}

fn local_gif(path: PathBuf) -> gif_search::klipy::GifResult {
    gif_search::klipy::GifResult {
        id: "animated".to_string(),
        title: "animated".to_string(),
        file: Some(path),
        kind: Some(gif_search::library::Kind::Gif),
        ..Default::default()
    }
}

#[test]
fn only_the_selected_library_cell_is_requested_as_an_animation() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));
    settle(&mut runtime, |state| {
        state.media.as_ref().unwrap().still_paths().len() > 1
    });

    let media = runtime.state.media.as_ref().unwrap();
    assert_eq!(
        media.animated_paths(),
        [item_path(&runtime.state, runtime.state.selected)],
        "only the selected cell is decoded as an animation"
    );
    assert!(
        media.still_paths().len() > 1,
        "the other visible cells are decoded as stills"
    );

    let still_index = (0..runtime.state.items.len())
        .find(|index| *index != runtime.state.selected)
        .expect("a visible still");
    let still = runtime.state.items[still_index].clone();
    let image_key = format!("{}-image", grid::cell_key(&still));
    for _ in 0..500 {
        if runtime.find(&image_key).is_some() {
            break;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(runtime.find(&image_key).is_some(), "the still decoded");
    assert!(
        runtime.find(&grid::loading_key(&still)).is_none(),
        "a decoded still shows no Loading..."
    );
}

#[test]
fn moving_the_selection_requests_the_new_cell_as_an_animation_and_the_old_as_a_still() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = render(start(dir.path(), source));
    settle(&mut runtime, |state| {
        state.media.as_ref().unwrap().still_paths().len() > 1
    });
    let old = item_path(&runtime.state, 0);
    let new = item_path(&runtime.state, 1);

    runtime.update(|state, _| state.selected = 1);
    settle(&mut runtime, |state| {
        state.media.as_ref().unwrap().still_paths().contains(&old)
    });

    let media = runtime.state.media.as_ref().unwrap();
    assert_eq!(media.animated_paths(), [new], "the new selection animates");
    assert!(
        media.still_paths().contains(&old),
        "the previously selected cell is back to a still"
    );
    assert_eq!(
        media.decodes(),
        2,
        "the newly selected cell decoded once more"
    );
}

#[test]
fn a_still_library_image_decodes_only_the_first_frame() {
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(fixture("animated.gif"));

    let still = wait_for(|| media.image(&item, image_side(), 2.0, false));
    still.wait().unwrap();
    assert!(!still.is_animated(), "a still cell holds one frame");

    let animated = wait_for(|| media.image(&item, image_side(), 2.0, true));
    animated.wait().unwrap();
    assert!(animated.is_animated(), "the selected cell keeps its frames");
}

#[test]
fn a_small_animation_keeps_every_frame_decoded() {
    // `animated.gif`: two 48×48 frames, smaller than the cell, so nothing is scaled, and far
    // under the streaming threshold. No setup check reads the threshold: a mutated one must fail
    // the assertion below, not the setup.
    let frames = 2;
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(fixture("animated.gif"));
    // A still is frame 0 alone: one frame's mip chain, as Rune counts it.
    let still = wait_for(|| media.image(&item, image_side(), 2.0, false));
    still.wait().unwrap();
    let frame = still.decoded_bytes();

    let animated = media.local_image(&fixture("animated.gif"), image_side(), 2.0);
    animated.wait().unwrap();
    assert!(animated.is_animated());
    assert_eq!(
        animated.decoded_bytes(),
        frames * frame,
        "a small animation holds every frame instead of streaming"
    );
}

#[test]
fn a_large_animation_animates_at_cell_size_without_holding_every_frame() {
    // `large.gif`: 24 distinct 600×600 frames, wider than the cell's pixels at scale 2.
    let (frames, source_side) = (24, 600);
    let scale = 2.0;
    let cell_px = (image_side() * scale).ceil() as u32;
    assert!(source_side > cell_px, "the fixture is larger than the cell");
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let url = "https://example.test/large-sm.gif";
    media.put_bytes(url, fs::read(fixture("large.gif")).unwrap());
    let mut remote = result(0);
    remote.thumb.url = url.to_string();

    for (path, image) in [
        (
            "local",
            media.local_image(&fixture("large.gif"), image_side(), scale),
        ),
        (
            "remote",
            media.image(&remote, image_side(), scale, false).unwrap(),
        ),
    ] {
        let [w, h] = image.wait().unwrap();
        // One frame with its mip chain, as Rune counts it.
        let frame = |w: u32, h: u32| w as usize * h as usize * 16 / 3;
        let full = frames * frame(source_side, source_side);
        println!(
            "{path}: [{w}, {h}], {} decoded bytes",
            image.decoded_bytes()
        );
        assert!(image.is_animated(), "the {path} animation still plays");
        assert_eq!(
            w.max(h),
            cell_px,
            "the {path} animation decodes at cell size"
        );
        assert!(
            frames * frame(w, h) > media::STREAM_ANIMATIONS_OVER as usize,
            "the setup must cross the streaming threshold"
        );
        assert!(
            image.decoded_bytes() <= 3 * frame(w, h),
            "the {path} animation holds {} bytes, more than three frames (its full decode is {full})",
            image.decoded_bytes()
        );
    }
}

/// Polls `attempt` until it yields a value; panics when it never does.
fn wait_for<T>(mut attempt: impl FnMut() -> Option<T>) -> T {
    for _ in 0..500 {
        if let Some(value) = attempt() {
            return value;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the image never became available");
}

/// The image handle once it has decoded, at `[width, height]`.
fn decoded_size(image: &rune::Image) -> [u32; 2] {
    image.wait().unwrap();
    image.size().expect("decoded size")
}

#[test]
fn a_replaced_library_file_shows_its_new_still() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cat.gif");
    fs::copy(fixture("square.gif"), &path).unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(path.clone());
    assert_eq!(
        decoded_size(&wait_for(|| media.image(&item, image_side(), 2.0, false))),
        [80, 80]
    );

    fs::remove_file(&path).unwrap();
    fs::copy(fixture("portrait.gif"), &path).unwrap();
    let replaced = wait_for(|| {
        media
            .image(&item, image_side(), 2.0, false)
            .filter(|image| image.wait().is_ok() && image.size() == Some([60, 100]))
    });
    assert_eq!(decoded_size(&replaced), [60, 100]);
}

#[test]
fn an_animated_file_replaced_under_the_same_name_decodes_the_new_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cat.gif");
    fs::copy(fixture("square.gif"), &path).unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));

    let first = media.local_image(&path, image_side(), 2.0);
    assert_eq!(first.wait().unwrap(), [80, 80]);
    drop(first);

    fs::remove_file(&path).unwrap();
    fs::copy(fixture("portrait.gif"), &path).unwrap();
    let replaced = media.local_image(&path, image_side(), 2.0);

    assert_eq!(
        replaced.wait().unwrap(),
        [60, 100],
        "a changed file stamp drops the old animated decode"
    );
}

#[test]
fn an_unreadable_file_falls_back_without_loading_text() {
    let dir = tempfile::tempdir().unwrap();
    let bad_path = dir.path().join("bad.gif");
    fs::create_dir(&bad_path).unwrap();
    let good = local_gif(fixture("square.gif"));
    let bad = gif_search::klipy::GifResult {
        id: "bad".to_string(),
        title: "Bad".to_string(),
        file: Some(bad_path),
        kind: Some(gif_search::library::Kind::Gif),
        ..Default::default()
    };
    let mut state = AppState {
        items: vec![good, bad.clone()],
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);

    let loading = grid::loading_key(&bad);
    let mut cleared = false;
    for _ in 0..500 {
        runtime.frame(1.0 / 60.0);
        if runtime.find(&loading).is_none() {
            cleared = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    assert!(cleared, "a failed read must not keep Loading...");
    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&bad)))
            .is_none(),
        "the title fallback replaces the media"
    );
}

#[test]
fn a_cached_library_file_is_not_pending() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cat.gif");
    fs::copy(fixture("square.gif"), &path).unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(path);

    let still = wait_for(|| media.image(&item, image_side(), 2.0, false));
    still.wait().unwrap();

    assert!(
        !media.is_pending(&item),
        "a file whose bytes are loaded is not pending"
    );
}

#[test]
fn a_missing_library_file_is_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(dir.path().join("gone.gif"));
    let mut landed = 0;
    for _ in 0..10 {
        assert!(media.image(&item, image_side(), 2.0, false).is_none());
        std::thread::sleep(std::time::Duration::from_millis(5));
        landed += usize::from(media.take_landed());
    }
    assert_eq!(landed, 0, "no read is started for a missing file");
}

#[test]
fn an_unreadable_library_file_is_read_once_until_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cat.gif");
    fs::create_dir(&path).unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(path);
    let mut landed = 0;
    for _ in 0..10 {
        assert!(media.image(&item, image_side(), 2.0, false).is_none());
        std::thread::sleep(std::time::Duration::from_millis(20));
        landed += usize::from(media.take_landed());
    }
    assert_eq!(
        landed, 1,
        "the failed read lands once, not on every view pass"
    );
}

#[test]
fn an_evicted_library_file_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let items: Vec<_> = (0..=BYTES_CACHE_ENTRIES)
        .map(|index| {
            let path = dir.path().join(format!("g{index:03}.gif"));
            fs::copy(fixture("square.gif"), &path).unwrap();
            local_gif(path)
        })
        .collect();
    for item in &items {
        wait_for(|| media.image(item, image_side(), 2.0, false))
            .wait()
            .unwrap();
    }
    wait_for(|| media.image(&items[0], image_side(), 2.0, false));
}

#[test]
fn a_finished_decode_makes_poll_report_a_change() {
    let path = fixture("square.gif");
    let mut state = AppState {
        items: vec![local_gif(path.clone())],
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let image = runtime
        .state
        .media
        .as_ref()
        .expect("media")
        .local_image(&path, image_side(), 2.0);
    image.wait().unwrap();

    let mut changed = false;
    runtime.update(|state, tx| changed = app::poll(state, 0.0, tx));
    assert!(changed, "a finished decode is a visible change");
    runtime.update(|state, tx| changed = app::poll(state, 0.0, tx));
    assert!(!changed, "the finished decode is reported only once");
}

#[test]
fn a_still_cell_swaps_its_loading_text_for_the_image_once_decoded() {
    // The selected item has no thumbnail, so it never loads or repaints: only the still's own
    // decode landing can re-run the view.
    let selected = GifResult {
        id: "nothing".to_string(),
        title: "Nothing".to_string(),
        ..GifResult::default()
    };
    let still = local_gif(fixture("square.gif"));
    let mut state = AppState {
        items: vec![selected, still.clone()],
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    let loading = grid::loading_key(&still);
    let image_key = format!("{}-image", grid::cell_key(&still));
    assert!(runtime.find(&loading).is_some(), "the still starts pending");

    for _ in 0..500 {
        if runtime.find(&image_key).is_some() {
            break;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        runtime.find(&image_key).is_some(),
        "the decoded still replaces its Loading... without any input"
    );
    assert!(runtime.find(&loading).is_none());
}

#[test]
fn a_landed_still_makes_poll_report_a_change() {
    let dir = tempfile::tempdir().unwrap();
    library_dir(dir.path(), 200);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let mut runtime = Runtime::new(
        start(dir.path(), source),
        view,
        app::WINDOW_SIZE,
        Env::new(true, 2.0),
    );
    app::setup(&mut runtime.state, std::sync::Arc::new(|| {}));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    assert!(
        runtime.state.media.as_ref().unwrap().still_paths().len() > 1,
        "the view asked for the still cells"
    );

    let mut changed = false;
    for _ in 0..500 {
        let seen = std::cell::Cell::new(false);
        runtime.update(|state, tx| seen.set(app::poll(state, 0.0, tx)));
        if seen.get() {
            changed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        changed,
        "poll reports the landed read so the view runs again"
    );
}

/// Every file under `dir` with its bytes, sorted by path.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn rendering_library_stills_writes_nothing_to_the_library_directory() {
    let dir = tempfile::tempdir().unwrap();
    let library = library_dir(dir.path(), 8);
    let source: Rc<dyn GifSource> = Rc::new(FakeSource::default());
    let state = start(dir.path(), source);
    let before = tree(&library);

    let mut runtime = render(state);
    let stills: Vec<String> = (0..runtime.state.items.len())
        .filter(|index| *index != runtime.state.selected)
        .map(|index| format!("{}-image", grid::cell_key(&runtime.state.items[index])))
        .collect();
    for _ in 0..500 {
        if stills.iter().all(|key| runtime.find(key).is_some()) {
            break;
        }
        runtime.frame(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        stills.iter().all(|key| runtime.find(key).is_some()),
        "every still painted"
    );

    assert_eq!(tree(&library), before);
}
