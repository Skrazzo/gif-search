//! Library media in the grid: fit, aspect ratio, fallbacks and animation facts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::klipy::GifResult;
use gif_search::library::Kind;
use gif_search::ui::grid;
use rune::{Env, Runtime};

const SCALE: f32 = 2.0;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn local_item(id: &str, path: PathBuf) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: id.to_string(),
        file: Some(path),
        kind: Some(Kind::Gif),
        ..GifResult::default()
    }
}

fn state_with(items: Vec<GifResult>) -> AppState {
    let mut state = AppState {
        items,
        mode: Mode::Home,
        ..AppState::default()
    };
    app::setup(&mut state, Arc::new(|| {}));
    state
}

fn runtime(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, SCALE));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime
}

/// Decodes the same handles the view asks for, then commits one more frame. The selected item
/// (the first one here) is an animation; the others are the still frames the grid shows.
fn decode_visible(runtime: &mut Runtime<AppState>) {
    let items = runtime.state.items.clone();
    let selected = runtime.state.selected;
    let mut handles = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.file.is_none() {
            continue;
        }
        let media = runtime.state.media.as_ref().expect("media");
        let mut handle = None;
        for _ in 0..500 {
            if let Some(image) = media.image(item, SCALE, index == selected) {
                handle = Some(image);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        handles.push(handle.unwrap_or_else(|| panic!("{} never became available", item.id)));
    }
    // Keep every handle alive until after the commit: dropping the last handle releases the
    // decoded pixels, and the next view would request a fresh (still pending) decode.
    for image in &handles {
        let _ = image.wait();
    }
    runtime.update(|_, tx| tx.instant());
    runtime.frame(1.0 / 60.0);
    drop(handles);
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
    runtime
        .presented(key)
        .unwrap_or_else(|| panic!("{key} exists"))
        .0
}

#[test]
fn library_items_paint_an_image_inside_the_cell() {
    let items: Vec<GifResult> = [
        ("portrait", "portrait.gif"),
        ("square", "square.gif"),
        ("wide", "wide.gif"),
    ]
    .into_iter()
    .map(|(id, name)| local_item(id, fixture(name)))
    .collect();
    let mut runtime = runtime(state_with(items.clone()));
    decode_visible(&mut runtime);

    for item in &items {
        let image_key = format!("{}-image", grid::cell_key(item));
        let cell = rect(&runtime, &grid::cell_key(item));
        let image = rect(&runtime, &image_key);

        assert!(image[2] > 0.0 && image[3] > 0.0, "{image_key} painted");
        assert!(
            image[0] >= cell[0] && image[1] >= cell[1],
            "inside the cell"
        );
        assert!(
            image[0] + image[2] <= cell[0] + cell[2] + 0.5,
            "{image_key} stays within the cell width"
        );
        assert!(
            image[1] + image[3] <= cell[1] + cell[3] + 0.5,
            "{image_key} stays within the cell height"
        );
        assert!(image[2] <= grid::CELL_WIDTH && image[3] <= grid::CELL_HEIGHT);
    }
}

#[test]
fn the_painted_image_fits_the_cell_image_box() {
    let wide = local_item("wide", fixture("wide.gif"));
    let portrait = local_item("portrait", fixture("portrait.gif"));
    let mut runtime = runtime(state_with(vec![wide.clone(), portrait.clone()]));
    decode_visible(&mut runtime);

    let max_w = grid::CELL_WIDTH - 2.0 * grid::PADDING;
    let max_h = grid::CELL_HEIGHT - 2.0 * grid::PADDING - grid::TITLE_HEIGHT - grid::IMAGE_GAP;
    let wide_rect = rect(&runtime, &format!("{}-image", grid::cell_key(&wide)));
    let portrait_rect = rect(&runtime, &format!("{}-image", grid::cell_key(&portrait)));

    assert!(
        (wide_rect[2] - max_w).abs() < 0.5,
        "a wide image fills the box width: {wide_rect:?} vs {max_w}"
    );
    assert!(
        (portrait_rect[3] - max_h).abs() < 0.5,
        "a tall image fills the box height: {portrait_rect:?} vs {max_h}"
    );
}

#[test]
fn every_source_keeps_its_aspect_ratio() {
    let mut runtime = runtime(state_with(vec![
        local_item("portrait", fixture("portrait.gif")),
        local_item("square", fixture("square.gif")),
        local_item("wide", fixture("wide.gif")),
    ]));
    decode_visible(&mut runtime);

    let media = runtime.state.media.as_ref().unwrap();
    for (id, name) in [
        ("portrait", "portrait.gif"),
        ("square", "square.gif"),
        ("wide", "wide.gif"),
    ] {
        let path = fixture(name);
        let image = media.local_image(&path, SCALE);
        let [source_w, source_h] = image.wait().unwrap();
        let item = local_item(id, path);
        let painted = rect(&runtime, &format!("{}-image", grid::cell_key(&item)));
        let source_ratio = source_w as f32 / source_h as f32;
        let painted_ratio = painted[2] / painted[3];
        assert!(
            (source_ratio - painted_ratio).abs() < 0.02,
            "{id}: source {source_ratio} painted {painted_ratio} rect {painted:?}"
        );
    }
}

#[test]
fn a_missing_file_renders_the_text_fallback_instead_of_panicking() {
    let missing = PathBuf::from("/tmp/opencode/gif-search-no-such-file.gif");
    let item = local_item("gone", missing);
    let mut runtime = runtime(state_with(vec![item.clone()]));
    decode_visible(&mut runtime);

    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&item)))
            .is_none(),
        "no image element for a missing file"
    );
    let title = runtime
        .elements()
        .into_iter()
        .any(|element| element.text.as_deref() == Some("gone"));
    assert!(title, "the cell still shows its title");
}

#[test]
fn an_undecodable_file_renders_the_text_fallback() {
    let item = local_item("broken", fixture("broken.gif"));
    let mut runtime = runtime(state_with(vec![item.clone()]));
    decode_visible(&mut runtime);

    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&item)))
            .is_none()
    );
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("broken"))
    );
}

#[test]
fn an_animated_gif_decodes_as_an_animation() {
    let mut state = state_with(vec![local_item("animated", fixture("animated.gif"))]);
    app::setup(&mut state, Arc::new(|| {}));
    let media = state.media.as_ref().unwrap();
    let image = media.local_image(&fixture("animated.gif"), SCALE);

    image.wait().unwrap();

    assert!(image.is_animated(), "Rune keeps the GIF frames animated");
}

#[test]
fn downloaded_thumbnail_bytes_render_a_remote_result() {
    let bytes: std::sync::Arc<[u8]> = std::fs::read(fixture("square.gif")).unwrap().into();
    let url = "https://example.test/thumb.gif";
    let item = GifResult {
        id: "remote".to_string(),
        title: "Remote".to_string(),
        thumb: gif_search::klipy::Media {
            url: url.to_string(),
            width: 80,
            height: 80,
        },
        ..GifResult::default()
    };
    let state = state_with(vec![item.clone()]);
    state.media.as_ref().unwrap().put_bytes(url, bytes.clone());
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, SCALE));
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);

    let image = runtime
        .state
        .media
        .as_ref()
        .unwrap()
        .image(&item, SCALE, true)
        .expect("cached remote bytes");
    image.wait().unwrap();
    runtime.update(|_, tx| tx.instant());
    runtime.frame(1.0 / 60.0);
    drop(image);

    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&item)))
            .is_some(),
        "the downloaded bytes are painted"
    );
}

#[test]
fn a_still_webp_renders_as_a_still_image() {
    let mut item = local_item("still", fixture("still.webp"));
    item.kind = Some(Kind::Webp);
    let mut runtime = runtime(state_with(vec![item.clone()]));
    decode_visible(&mut runtime);

    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&item)))
            .is_some()
    );
}
