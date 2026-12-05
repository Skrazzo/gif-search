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
fn decoded_thumbnails_fill_the_image_box() {
    let (max_w, max_h) = grid::image_box();
    for name in ["portrait", "square", "wide"] {
        let path = fixture(&format!("{name}.gif"));
        let item = local_item(name, path.clone());
        let mut runtime = runtime(state_with(vec![item.clone()]));
        let image_key = format!("{}-image", grid::cell_key(&item));
        let spinner = grid::spinner_key(&item);

        assert!(
            runtime.find(&spinner).is_some(),
            "{name}: the pending cell shows its spinner"
        );
        assert!(
            runtime.find(&image_key).is_none(),
            "{name}: no image element before the decode lands"
        );

        let image = runtime
            .state
            .media
            .as_ref()
            .expect("media")
            .local_image(&path, SCALE);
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
        assert!(runtime.find(&spinner).is_none(), "{name}: spinner replaced");
        drop(image);
    }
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
fn a_pending_cell_shows_a_spinner_until_its_image_lands() {
    let path = fixture("square.gif");
    let item = local_item("cat", path.clone());
    let mut runtime = runtime(state_with(vec![item.clone()]));
    let spinner = grid::spinner_key(&item);
    let image_key = format!("{}-image", grid::cell_key(&item));

    assert!(
        runtime.find(&spinner).is_some(),
        "the pending cell shows its spinner"
    );
    assert!(
        runtime.animating,
        "the spinner keeps the frame clock running while visible"
    );
    assert!(
        runtime.find(&image_key).is_none(),
        "no image element before the decode lands"
    );

    let image = runtime
        .state
        .media
        .as_ref()
        .expect("media")
        .local_image(&path, SCALE);
    image.wait().unwrap();
    for _ in 0..3 {
        runtime.frame(1.0 / 60.0);
    }

    assert!(runtime.find(&spinner).is_none(), "the spinner is replaced");
    assert!(
        runtime.find(&image_key).is_some(),
        "the image element is present once decoded"
    );
    drop(image);
}

#[test]
fn the_spinner_turns_while_its_cell_is_visible() {
    let item = local_item("cat", fixture("square.gif"));
    let mut runtime = runtime(state_with(vec![item.clone()]));
    let spinner = grid::spinner_key(&item);
    let phase = |runtime: &Runtime<AppState>| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(spinner.as_str()))
            .and_then(|element| element.loop_phase)
    };

    let first = phase(&runtime).expect("the spinner owns a loop phase");
    for _ in 0..10 {
        runtime.frame(1.0 / 60.0);
    }
    let second = phase(&runtime).expect("the spinner keeps its loop phase");

    assert_ne!(first, second, "the spinner turns with the frame clock");
}

#[test]
fn a_missing_file_renders_the_text_fallback_instead_of_panicking() {
    let missing = PathBuf::from("/tmp/opencode/gif-search-no-such-file.gif");
    let item = local_item("gone", missing);
    // The first item is the selected cell, which always gets an animated handle; the missing
    // file is a still cell, the kind that shows a spinner while its bytes are on their way.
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
        runtime.find(&grid::spinner_key(&item)).is_none(),
        "a missing file is not on its way, so it shows no spinner"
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
