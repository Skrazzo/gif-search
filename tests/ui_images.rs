//! Library media in the grid: fit, aspect ratio, fallbacks and animation facts.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gif_search::app::{self, AppState, Mode, view};
use gif_search::klipy::GifResult;
use gif_search::library::Kind;
use gif_search::ui::grid;
use rune::{Env, Runtime};

const SCALE: f32 = 2.0;

/// The side the grid draws (and decodes) a cell image at in the default window.
fn image_side() -> f32 {
    grid::image_side(app::WINDOW_SIZE.0)
}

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
            if let Some(image) = media.image(item, image_side(), SCALE, index == selected) {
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
        let cell = rect(&runtime, &grid::box_key(item));
        let image = rect(&runtime, &image_key);

        assert!(image[2] > 0.0 && image[3] > 0.0, "{image_key} painted");
        assert!(image[0] >= cell[0] && image[1] >= cell[1], "inside the box");
        assert!(
            image[0] + image[2] <= cell[0] + cell[2] + 0.5,
            "{image_key} stays within the cell width"
        );
        assert!(
            image[1] + image[3] <= cell[1] + cell[3] + 0.5,
            "{image_key} stays within the cell height"
        );
    }
}

#[test]
fn the_media_fills_the_box_inside_its_inner_padding() {
    let wide = local_item("wide", fixture("wide.gif"));
    let portrait = local_item("portrait", fixture("portrait.gif"));
    let mut runtime = runtime(state_with(vec![wide.clone(), portrait.clone()]));
    decode_visible(&mut runtime);

    for item in [&wide, &portrait] {
        let media_box = rect(&runtime, &grid::box_key(item));
        let image = rect(&runtime, &format!("{}-image", grid::cell_key(item)));
        let inset = [
            image[0] - media_box[0],
            image[1] - media_box[1],
            media_box[0] + media_box[2] - image[0] - image[2],
            media_box[1] + media_box[3] - image[1] - image[3],
        ];
        for side in inset {
            assert!(
                (side - grid::BOX_PADDING).abs() < 0.5,
                "{}: the media sits {} inside the box: {inset:?}",
                item.id,
                grid::BOX_PADDING
            );
        }
    }
}

#[test]
fn decoded_thumbnails_fill_the_image_box() {
    let (max_w, max_h) = (image_side(), image_side());
    for name in ["portrait", "square", "wide"] {
        let path = fixture(&format!("{name}.gif"));
        let item = local_item(name, path.clone());
        let mut runtime = runtime(state_with(vec![item.clone()]));
        let image_key = format!("{}-image", grid::cell_key(&item));
        let loading = grid::loading_key(&item);

        assert!(
            runtime.find(&loading).is_some(),
            "{name}: the pending cell shows Loading..."
        );
        assert!(
            runtime.find(&image_key).is_none(),
            "{name}: no image element before the decode lands"
        );

        let image =
            runtime
                .state
                .media
                .as_ref()
                .expect("media")
                .local_image(&path, image_side(), SCALE);
        image.wait().unwrap();
        for _ in 0..3 {
            runtime.frame(1.0 / 60.0);
        }

        let after = rect(&runtime, &image_key);
        assert_eq!(
            (after[2], after[3]),
            (max_w, max_h),
            "{name}: the decoded image fills the image box"
        );
        assert!(
            runtime.find(&loading).is_none(),
            "{name}: Loading... replaced"
        );
        drop(image);
    }
}

#[test]
fn a_wider_window_decodes_the_media_at_the_larger_size_it_draws() {
    let path = fixture("large.gif");
    let item = local_item("big", path.clone());
    let mut runtime = runtime(state_with(vec![item.clone()]));
    let width = app::WINDOW_SIZE.0 + 200.0;
    runtime.set_viewport((width, app::WINDOW_SIZE.1), SCALE);
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }
    let drawn = grid::image_side(runtime.state.grid_width);
    assert!(drawn > image_side(), "the setup grows the cell: {drawn}");

    let media = runtime.state.media.as_ref().expect("media");
    let decodes = media.decodes();
    let image = media.local_image(&path, drawn, SCALE);
    assert_eq!(
        media.decodes(),
        decodes,
        "the view already decoded the selected cell at the size it draws"
    );
    let [w, h] = image.wait().unwrap();
    assert_eq!(
        w.max(h),
        (drawn * SCALE).ceil() as u32,
        "fitted to the drawn square"
    );
    runtime.update(|_, tx| tx.instant());
    runtime.frame(1.0 / 60.0);
    let painted = rect(&runtime, &format!("{}-image", grid::cell_key(&item)));
    assert_eq!((painted[2], painted[3]), (drawn, drawn));
    drop(image);
}

/// The fit mode has no `ElementInfo` field, so guard the source that decides it: the cell
/// letterboxes inside the fixed box instead of cropping to fill it.
#[test]
fn grid_thumbnails_are_fitted_not_cropped() {
    let source = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("ui")
            .join("grid.rs"),
    )
    .unwrap();
    assert!(
        source.contains("SurfaceFit::Fit"),
        "the cell paints its image with Fit"
    );
    assert!(
        !source.contains("SurfaceFit::Fill"),
        "the cell never crops its image with Fill"
    );
}

#[test]
fn a_pending_cell_shows_loading_text_until_its_image_lands() {
    let path = fixture("square.gif");
    let item = local_item("cat", path.clone());
    let mut runtime = runtime(state_with(vec![item.clone()]));
    let loading = grid::loading_key(&item);
    let image_key = format!("{}-image", grid::cell_key(&item));

    assert!(
        runtime.find(&loading).is_some(),
        "the pending cell shows Loading..."
    );
    assert_eq!(
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(loading.as_str()))
            .and_then(|element| element.text)
            .as_deref(),
        Some("Loading..."),
        "the pending cell says Loading..."
    );
    assert!(
        runtime.find(&image_key).is_none(),
        "no image element before the decode lands"
    );

    let image =
        runtime
            .state
            .media
            .as_ref()
            .expect("media")
            .local_image(&path, image_side(), SCALE);
    image.wait().unwrap();
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }

    assert!(runtime.find(&loading).is_none(), "Loading... is replaced");
    assert!(
        runtime.find(&image_key).is_some(),
        "the image element is present once decoded"
    );
    drop(image);
}

#[test]
fn a_missing_file_renders_the_text_fallback_instead_of_panicking() {
    let missing = PathBuf::from("/tmp/opencode/gif-search-no-such-file.gif");
    let item = local_item("gone", missing);
    // The first item is the selected cell, which always gets an animated handle; the missing
    // file is a still cell, the kind that shows Loading... while its bytes are on their way.
    let selected = local_item("square", fixture("square.gif"));
    let mut runtime = runtime(state_with(vec![selected, item.clone()]));
    assert_eq!(runtime.state.selected, 0);
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }

    assert!(
        runtime
            .find(&format!("{}-image", grid::cell_key(&item)))
            .is_none(),
        "no image element for a missing file"
    );
    assert!(
        runtime.find(&grid::loading_key(&item)).is_none(),
        "a missing file is not on its way, so it shows no Loading..."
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
    let image = media.local_image(&fixture("animated.gif"), image_side(), SCALE);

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
            ..Default::default()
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
        .image(&item, image_side(), SCALE, true)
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
