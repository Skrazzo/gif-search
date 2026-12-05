//! Media window: only the visible grid rows decode or fetch, on both screens.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gif_search::app::{self, AppState, StartOptions, view};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::Library;
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use gif_search::ui::media::BYTES_CACHE_ENTRIES;
use gif_search::ui::{grid, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit, Tx};

#[derive(Default)]
struct FakeSource {
    downloads: RefCell<Vec<String>>,
    failing: RefCell<bool>,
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
            Ok(vec![1, 2, 3])
        }
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn requirements() -> RequirementsEnv {
    RequirementsEnv {
        os: Os::Linux,
        session: Session::Wayland,
        path: vec![PathBuf::from("/usr/bin")],
        is_executable: Box::new(|_| true),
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
    let config = dir.join("config.toml");
    fs::write(&config, "api_key = \"test-key\"\n").unwrap();
    let home = dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();
    let library = Library::open(dir.join("library")).unwrap();

    app::start(StartOptions {
        config_path: &config,
        env: &env,
        requirements: &requirements,
        command: gif_search::cli::Command::Home,
        source: Some(source),
        library: Some(library),
        clipboard: None,
        runner: None,
        copy_once_dir: None,
        clock: None,
    })
}

fn render(mut state: AppState) -> Runtime<AppState> {
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

/// The item indices the media window admits right now.
fn window_items(state: &AppState) -> Vec<usize> {
    let items = state.visible_items();
    let columns = grid::columns(state.grid_width);
    let rows = items.len().div_ceil(columns);
    let visible = media::window(
        state.grid_viewport_h,
        state.scroll_y,
        rows,
        media::row_height(),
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
    let columns = grid::columns(state.grid_width);
    let rows_below_fold = (state.grid_viewport_h / media::row_height()).ceil() as usize + 1;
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
        tx.scroll_to_instant("grid", 0.0, media::row_height());
    });
    for _ in 0..4 {
        runtime.frame(1.0 / 60.0);
    }

    let after = window_items(&runtime.state);
    assert!(runtime.state.scroll_y > 0.0, "the scroll offset is tracked");
    assert_eq!(
        after[0],
        before[0] + grid::columns(runtime.state.grid_width)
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
fn a_failed_thumbnail_keeps_the_title_fallback_and_no_error() {
    let source = Rc::new(FakeSource::default());
    *source.failing.borrow_mut() = true;
    let mut state = AppState {
        mode: gif_search::app::Mode::Search,
        query: TextEdit::new("cats"),
        search_query: "cats".to_string(),
        source: source.clone(),
        items: vec![GifResult {
            id: "a".to_string(),
            title: "A result".to_string(),
            thumb: gif_search::klipy::Media {
                url: "https://example.test/a-sm.gif".to_string(),
                ..Default::default()
            },
            ..GifResult::default()
        }],
        ..AppState::default()
    };
    app::setup(&mut state, std::sync::Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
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
        tx.scroll_to_instant("grid", 0.0, media::row_height());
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
}

#[test]
fn a_still_library_image_decodes_only_the_first_frame() {
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(fixture("animated.gif"));

    let still = wait_for(|| media.image(&item, 2.0, false));
    still.wait().unwrap();
    assert!(!still.is_animated(), "a still cell holds one frame");

    let animated = wait_for(|| media.image(&item, 2.0, true));
    animated.wait().unwrap();
    assert!(animated.is_animated(), "the selected cell keeps its frames");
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
        decoded_size(&wait_for(|| media.image(&item, 2.0, false))),
        [80, 80]
    );

    fs::remove_file(&path).unwrap();
    fs::copy(fixture("portrait.gif"), &path).unwrap();
    let replaced = wait_for(|| {
        media
            .image(&item, 2.0, false)
            .filter(|image| image.wait().is_ok() && image.size() == Some([60, 100]))
    });
    assert_eq!(decoded_size(&replaced), [60, 100]);
}

#[test]
fn a_missing_library_file_is_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let media = gif_search::ui::media::Media::new(std::sync::Arc::new(|| {}));
    let item = local_gif(dir.path().join("gone.gif"));
    let mut landed = 0;
    for _ in 0..10 {
        assert!(media.image(&item, 2.0, false).is_none());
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
        assert!(media.image(&item, 2.0, false).is_none());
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
        wait_for(|| media.image(item, 2.0, false)).wait().unwrap();
    }
    wait_for(|| media.image(&items[0], 2.0, false));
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
