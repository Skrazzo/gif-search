//! Import screen: header, drop zone, one row of controls and the shared grid of dropped files,
//! which has focus, decodes lazily and loses a file to one `delete` press.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gif_search::app::{self, AppState, Mode, StartOptions, view};
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Page};
use gif_search::library::Library;
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use gif_search::ui::{grid, media};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const SCALE: f32 = 2.0;

/// Counts searches, so a test can prove the import screen never pages the hidden results.
#[derive(Default)]
struct FakeSource {
    searches: Cell<usize>,
}

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        self.searches.set(self.searches.get() + 1);
        Ok(Page::default())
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

fn start(dir: &Path) -> AppState {
    start_with(dir, Rc::new(FakeSource::default()))
}

fn start_with(dir: &Path, source: Rc<dyn GifSource>) -> AppState {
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
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, SCALE));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

fn advance(runtime: &mut Runtime<AppState>, frames: usize) {
    for _ in 0..frames {
        runtime.frame(1.0 / 60.0);
    }
}

fn key_event(combo: &Combo) -> KeyEvent {
    let key = match combo.key {
        ComboKey::Text(character) => Key::Text(character.to_string()),
        ComboKey::Enter => Key::Enter,
        ComboKey::Escape => Key::Escape,
        ComboKey::Left => Key::Left,
        ComboKey::Right => Key::Right,
        ComboKey::Up => Key::Up,
        ComboKey::Down => Key::Down,
    };
    KeyEvent {
        key,
        mods: Mods {
            ctrl: combo.ctrl,
            cmd: combo.cmd,
            shift: combo.shift,
            alt: combo.alt,
            ..Mods::default()
        },
    }
}

fn press(runtime: &mut Runtime<AppState>, action: Action) {
    let combo = runtime.state.config.keybinds.get(action)[0].clone();
    runtime.key(key_event(&combo));
    advance(runtime, 2);
}

fn open_import(runtime: &mut Runtime<AppState>) {
    press(runtime, Action::Import);
    assert_eq!(runtime.state.mode, Mode::Import);
}

fn drop_paths(runtime: &mut Runtime<AppState>, paths: Vec<PathBuf>) {
    let at = runtime.find("import-drop").expect("drop zone");
    runtime.drop_files(paths, Some(at));
    advance(runtime, 3);
}

fn copy_fixture(dir: &Path, from: &str, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::copy(fixture(from), &path).unwrap();
    path
}

fn files(dir: &Path, count: usize) -> Vec<PathBuf> {
    let files = dir.join("files");
    fs::create_dir_all(&files).unwrap();
    (0..count)
        .map(|index| copy_fixture(&files, "square.gif", &format!("p{index:03}.gif")))
        .collect()
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
    runtime
        .presented(key)
        .unwrap_or_else(|| panic!("{key} is laid out"))
        .0
}

fn element(runtime: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is in the tree"))
}

fn click(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("{key} shows"));
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(runtime, 2);
}

/// The queued file at `index`, as the grid shows it.
fn queued(runtime: &Runtime<AppState>, index: usize) -> GifResult {
    runtime.state.import_items[index].clone()
}

/// The import grid's visible window, in files.
fn visible_files(state: &AppState) -> Vec<usize> {
    let columns = grid::columns(state.grid_width);
    let rows = state.import_items.len().div_ceil(columns);
    media::window(
        state.grid_viewport_h,
        state.scroll_y,
        rows,
        media::row_height(state.grid_width),
    )
    .flat_map(|row| row * columns..((row + 1) * columns).min(state.import_items.len()))
    .collect()
}

fn image_key(item: &GifResult) -> String {
    format!("{}-image", grid::cell_key(item))
}

#[test]
fn opening_import_replaces_the_grid_and_keeps_the_footer() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    assert!(runtime.find("grid").is_some(), "home starts with the grid");

    open_import(&mut runtime);

    assert!(
        runtime.find("grid").is_none(),
        "the import screen replaces the results grid"
    );
    assert!(runtime.find("import-grid").is_some(), "with its own grid");
    assert!(runtime.find("import-drop").is_some(), "the drop zone shows");
    assert!(
        runtime.find("import-choose").is_none(),
        "import is drag-and-drop only: there is no file picker button"
    );
    assert!(runtime.find("footer-hints").is_some(), "the footer stays");
}

#[test]
fn the_header_is_the_shared_row_with_back_and_the_title_in_place_of_search() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    let home_header = rect(&runtime, "header");
    let search = rect(&runtime, "search");

    open_import(&mut runtime);

    assert_eq!(rect(&runtime, "header"), home_header, "the same header row");
    let back = rect(&runtime, "back");
    let title = element(&runtime, "import-title");
    assert_eq!(title.text.as_deref(), Some("Import files"));
    assert!(
        back[0] < title.rect[0],
        "the back button is left of the title"
    );
    assert_eq!(
        (title.rect[1], title.rect[3]),
        (search[1], search[3]),
        "the title sits where the search box would"
    );
    let arrow = runtime
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some("←"))
        .expect("the back arrow");
    assert_eq!(
        arrow.rect[1],
        title.rect[1] + title.inset[1],
        "the arrow's line box starts with the title's, so they share a baseline"
    );
    for key in ["back", "import-drop", "import-start"] {
        assert_eq!(
            element(&runtime, key).radius,
            8.0,
            "{key} has the shared radius"
        );
    }
    let divider = element(&runtime, "header-divider");
    assert_eq!(divider.rect[3], 1.0, "a 1 px divider");
    assert_eq!(divider.rect[2], app::WINDOW_SIZE.0, "spanning the window");
    assert_eq!(divider.fill, runtime.state.config.colors.border);
    assert!(
        (divider.rect[1] - (home_header[1] + home_header[3])).abs() < 0.5,
        "under the header"
    );
    let drop = rect(&runtime, "import-drop");
    assert!(
        drop[1] > divider.rect[1],
        "the drop zone is below the header"
    );
}

#[test]
fn the_back_button_returns_to_the_previous_view_without_importing() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 1));

    click(&mut runtime, "back");

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(!runtime.state.quit_requested, "back does not quit");
    assert!(
        runtime.state.library.as_ref().unwrap().entries().is_empty(),
        "nothing was imported"
    );
}

#[test]
fn the_controls_sit_in_one_row_and_the_progress_bar_fills_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 10));
    let drop = rect(&runtime, "import-drop");

    click(&mut runtime, "import-start");
    // Snap the bar's springs so the presented fill is the current fraction.
    runtime.update(|_, tx| tx.instant());
    advance(&mut runtime, 1);
    let Some((done, 10)) = runtime.state.import_progress else {
        panic!("mid-batch: {:?}", runtime.state.import_progress);
    };
    assert!(done < 10, "still importing");

    let start = rect(&runtime, "import-start");
    let compress = rect(&runtime, "import-compress");
    let progress = rect(&runtime, "import-progress-row");
    let controls = rect(&runtime, "import-controls");
    assert!(controls[1] > drop[1] + drop[3], "under the drop zone");
    let centre = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    for (name, part) in [("compress", compress), ("progress", progress)] {
        assert!(
            (centre(part) - centre(start)).abs() < 1.0,
            "{name} is on the button's row"
        );
    }
    assert!(
        start[0] + start[2] <= compress[0],
        "Import, then the checkbox"
    );
    assert!(
        compress[0] + compress[2] <= progress[0],
        "then the progress bar"
    );
    assert!(
        (progress[0] + progress[2] - (controls[0] + controls[2])).abs() < 0.5,
        "the progress bar fills the remaining width: {progress:?} in {controls:?}"
    );
    let track = rect(&runtime, "import-progress");
    let fill = rect(&runtime, "import-progress-fill");
    assert!(
        (fill[2] - track[2] * done as f32 / 10.0).abs() < 0.5,
        "{done} of ten files fill their share: {fill:?} of {track:?}"
    );
    assert_eq!(
        element(&runtime, "import-progress-text").text,
        Some(format!("{done} / 10"))
    );
}

#[test]
fn the_import_button_is_filled_with_the_accent_colour() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    assert_eq!(
        element(&runtime, "import-start").fill,
        runtime.state.config.colors.accent
    );
}

#[test]
fn the_progress_bar_shows_only_while_files_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 2));
    assert!(
        runtime.find("import-progress-row").is_none(),
        "no bar before the import starts"
    );
    assert!(runtime.find("import-progress-text").is_none());

    click(&mut runtime, "import-start");
    assert!(runtime.state.import_running);
    assert!(
        runtime.find("import-progress-row").is_some(),
        "the bar shows while importing"
    );

    advance(&mut runtime, 4);
    assert!(!runtime.state.import_running, "the batch finished");
    assert!(
        runtime.find("import-progress-row").is_none(),
        "no bar after the import"
    );
    runtime.update(|state, _| state.open_import());
    advance(&mut runtime, 1);
    assert!(
        runtime.find("import-progress-row").is_none(),
        "no stale bar on the next visit"
    );
}

#[test]
fn a_second_import_press_mid_batch_does_not_restart_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 10));
    click(&mut runtime, "import-start");
    let progress = runtime.state.import_progress;
    assert!(
        progress.is_some_and(|(done, total)| done > 0 && done < total),
        "mid-batch: {progress:?}"
    );

    runtime.update(|state, _| state.start_import());

    assert_eq!(runtime.state.import_progress, progress);
}

#[test]
fn import_with_an_empty_queue_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    click(&mut runtime, "import-start");

    assert!(!runtime.state.import_running);
    assert_eq!(runtime.state.import_progress, None);
    assert_eq!(runtime.state.status, None);
    assert_eq!(runtime.state.mode, Mode::Import);
}

#[test]
fn delete_mid_batch_keeps_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let paths = files(dir.path(), 10);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths.clone());
    click(&mut runtime, "import-start");
    assert!(runtime.state.import_running);

    press(&mut runtime, Action::Delete);

    let queued: Vec<_> = runtime
        .state
        .import_items
        .iter()
        .map(|item| item.file.clone().unwrap())
        .collect();
    assert_eq!(queued, paths);
}

#[test]
fn delete_on_an_empty_import_queue_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    press(&mut runtime, Action::Delete);

    assert!(runtime.state.import_items.is_empty());
    assert_eq!(runtime.state.mode, Mode::Import);
}

#[test]
fn the_skipped_count_shows_while_the_batch_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut paths = files(dir.path(), 1);
    let bad = dir.path().join("files").join("bad.gif");
    fs::write(&bad, b"not an image").unwrap();
    paths.insert(0, bad);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);

    click(&mut runtime, "import-start");

    assert_eq!(runtime.state.import_skipped, 1);
    let skipped = element(&runtime, "import-skipped").text.unwrap();
    assert!(skipped.starts_with("1 "), "{skipped:?}");
}

#[test]
fn the_compress_box_starts_checked_with_a_check_mark_and_toggles() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    assert!(runtime.state.import_compress, "compress starts checked");
    let check = rect(&runtime, "import-compress-check");
    let tick = rect(&runtime, "import-compress-box");
    assert!(
        check[0] >= tick[0] && check[0] + check[2] <= tick[0] + tick[2] + 0.5,
        "the check mark is inside the box: {check:?} in {tick:?}"
    );

    click(&mut runtime, "import-compress");
    assert!(!runtime.state.import_compress, "a click unchecks it");
    assert!(
        runtime.find("import-compress-check").is_none(),
        "an unchecked box has no check mark"
    );

    click(&mut runtime, "import-compress");
    assert!(runtime.state.import_compress, "a second click checks it");
    assert!(runtime.find("import-compress-check").is_some());
}

#[test]
fn the_check_mark_stays_inside_its_box() {
    let side = gif_search::ui::import::CHECKBOX_SIDE;
    let points = gif_search::ui::import::check_points([side, side]);
    let [start, corner, end] = points[..] else {
        panic!("a check mark is two strokes: {points:?}");
    };
    for [x, y] in [start, corner, end] {
        assert!((0.0..=side).contains(&x) && (0.0..=side).contains(&y));
    }
    assert!(
        start[0] < corner[0] && corner[0] < end[0],
        "drawn left to right"
    );
    assert!(corner[1] > start[1], "the short stroke goes down");
    assert!(
        end[1] < start[1],
        "the long stroke ends above where it started"
    );
    assert!(
        end[0] - corner[0] > corner[0] - start[0],
        "the second stroke is the long one"
    );
}

#[test]
fn dropped_files_show_in_shared_cells_with_name_and_size() {
    let dir = tempfile::tempdir().unwrap();
    let files_dir = dir.path().join("files");
    fs::create_dir_all(&files_dir).unwrap();
    let gif = copy_fixture(&files_dir, "square.gif", "square.gif");
    let png = copy_fixture(&files_dir, "pixel.png", "pixel.png");
    let text = files_dir.join("notes.txt");
    fs::write(&text, "not media").unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    drop_paths(&mut runtime, vec![gif.clone(), text, png.clone()]);

    assert_eq!(runtime.state.import_items.len(), 2, "the .txt is filtered");
    let side = grid::side(runtime.state.grid_width);
    for (index, path) in [gif, png].iter().enumerate() {
        let item = queued(&runtime, index);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let cell = grid::cell_key(&item);
        assert_eq!(
            element(&runtime, &format!("name-{cell}")).text,
            Some(name),
            "the caption names the file"
        );
        assert_eq!(
            element(&runtime, &format!("size-{cell}")).text,
            Some(grid::file_size(fs::metadata(path).unwrap().len())),
            "the caption reads the size from the source file"
        );
        let media_box = rect(&runtime, &grid::box_key(&item));
        assert_eq!((media_box[2], media_box[3]), (side, side), "a square cell");
    }
}

#[test]
fn two_files_of_one_name_get_two_cells() {
    let dir = tempfile::tempdir().unwrap();
    let one = dir.path().join("one");
    let two = dir.path().join("two");
    fs::create_dir_all(&one).unwrap();
    fs::create_dir_all(&two).unwrap();
    let paths = vec![
        copy_fixture(&one, "square.gif", "cat.gif"),
        copy_fixture(&two, "square.gif", "cat.gif"),
    ];
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);

    for index in 0..2 {
        let item = queued(&runtime, index);
        assert!(runtime.find(&grid::box_key(&item)).is_some());
    }
    assert_ne!(
        grid::cell_key(&queued(&runtime, 0)),
        grid::cell_key(&queued(&runtime, 1))
    );
}

#[test]
fn an_unsupported_file_is_not_queued_but_counted_as_skipped_once() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    fs::write(&text, "not media").unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    // The queue's own guard, as a portal can bypass the drop filter; a second drop of the same
    // file is not a second skip.
    runtime.update(|state, _| state.add_import_files(&[text.clone()]));
    runtime.update(|state, _| state.add_import_files(&[text]));
    advance(&mut runtime, 2);

    assert!(runtime.state.import_items.is_empty(), "nothing is queued");
    assert_eq!(
        element(&runtime, "import-skipped").text,
        Some(format!("1 {}", app::STATUS_SKIPPED)),
        "the screen counts it as skipped"
    );
}

#[test]
fn a_dropped_unsupported_file_counts_in_the_finished_imports_skipped_total() {
    let dir = tempfile::tempdir().unwrap();
    let gif = copy_fixture(dir.path(), "square.gif", "square.gif");
    let text = dir.path().join("notes.txt");
    fs::write(&text, "not media").unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);

    drop_paths(&mut runtime, vec![gif, text]);
    assert_eq!(
        runtime.state.import_items.len(),
        1,
        "only the GIF is queued"
    );
    click(&mut runtime, "import-start");
    advance(&mut runtime, 5);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert_eq!(
        runtime.state.status,
        Some(format!(
            "{} 1 · 1 {}",
            app::STATUS_IMPORTED,
            app::STATUS_SKIPPED
        ))
    );
}

#[test]
fn a_200_file_drop_decodes_only_the_visible_rows() {
    let dir = tempfile::tempdir().unwrap();
    let paths = files(dir.path(), 200);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    let before = runtime.state.media.as_ref().unwrap().requested().len();

    drop_paths(&mut runtime, paths);

    let visible = visible_files(&runtime.state);
    assert!(runtime.state.grid_viewport_h > 0.0, "the grid is laid out");
    assert!(visible.len() < 200, "the window is bounded");
    let requested = runtime.state.media.as_ref().unwrap().requested();
    assert_eq!(
        requested.len() - before,
        visible.len(),
        "only the visible rows decode"
    );
    let off_screen = media::media_key(&queued(&runtime, 199));
    assert!(
        !requested.contains(&off_screen),
        "an off-screen file never decodes"
    );
    let media = runtime.state.media.as_ref().unwrap();
    let first = runtime.state.import_items[0].file.clone().unwrap();
    assert_eq!(
        media.animated_paths(),
        [first.display().to_string()],
        "only the selected cell animates, like the home grid"
    );
}

#[test]
fn scrolling_the_import_grid_admits_the_next_row() {
    let dir = tempfile::tempdir().unwrap();
    let paths = files(dir.path(), 40);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);
    let media = runtime.state.media.as_ref().unwrap();
    let first = queued(&runtime, 0);
    let image = media.local_image(
        first.file.as_ref().unwrap(),
        grid::image_side(runtime.state.grid_width),
        SCALE,
    );
    image.wait().expect("fixture decodes");
    runtime.update(|_, tx| tx.instant());
    advance(&mut runtime, 2);
    assert!(
        runtime.find(&image_key(&first)).is_some(),
        "the first row paints"
    );

    let row = media::row_height(runtime.state.grid_width);
    runtime.update(|_, tx: &mut rune::Tx| tx.scroll_to_instant("import-grid", 0.0, row));
    advance(&mut runtime, 4);

    assert!(runtime.state.scroll_y > 0.0, "the scroll is tracked");
    let after = visible_files(&runtime.state);
    let columns = grid::columns(runtime.state.grid_width);
    assert_eq!(after[0], columns, "one row scrolled");
    assert!(
        runtime.find(&image_key(&first)).is_none(),
        "the first row no longer paints"
    );
    drop(image);
}

#[test]
fn the_import_grid_has_focus_and_movement_moves_a_clamped_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("import-grid"),
        "the grid has focus on the import screen"
    );
    drop_paths(&mut runtime, files(dir.path(), 6));
    let columns = grid::columns(runtime.state.grid_width);
    assert!(columns < 6, "two rows");

    press(&mut runtime, Action::MoveRight);
    assert_eq!(runtime.state.selected, 1);
    press(&mut runtime, Action::MoveDown);
    assert_eq!(runtime.state.selected, (1 + columns).min(5));
    press(&mut runtime, Action::MoveDown);
    assert_eq!(runtime.state.selected, (1 + columns).min(5), "clamped");
    for _ in 0..8 {
        press(&mut runtime, Action::MoveRight);
    }
    assert_eq!(runtime.state.selected, 5, "clamped to the list");
    press(&mut runtime, Action::MoveUp);
    assert_eq!(runtime.state.selected, 5 - columns);
    press(&mut runtime, Action::MoveLeft);
    assert_eq!(runtime.state.selected, 4 - columns);

    advance(&mut runtime, 20);
    let selected = queued(&runtime, runtime.state.selected);
    let border = element(&runtime, &grid::ring_key(&selected))
        .border_color
        .expect("the selected box has a border");
    let accent = runtime.state.config.colors.accent;
    for (got, want) in [
        (border.r, accent.r),
        (border.g, accent.g),
        (border.b, accent.b),
    ] {
        assert!((got - want).abs() < 0.01, "accent border: {border:?}");
    }
    let other = queued(&runtime, runtime.state.selected + 1);
    assert_eq!(
        element(&runtime, &grid::box_key(&other)).border_color,
        None,
        "only the selected box has a border"
    );
    assert!(
        runtime.find(&grid::ring_key(&other)).is_none(),
        "only the selected box has a ring"
    );
}

#[test]
fn the_selection_stays_scrolled_into_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 40));

    for _ in 0..6 {
        press(&mut runtime, Action::MoveDown);
    }
    advance(&mut runtime, 20);

    let selected = queued(&runtime, runtime.state.selected);
    let cell = rect(&runtime, &grid::box_key(&selected));
    let viewport = rect(&runtime, "import-grid");
    assert!(runtime.state.scroll_y > 0.0, "the grid scrolled");
    assert!(
        cell[1] >= viewport[1] - 0.5 && cell[1] + cell[3] <= viewport[1] + viewport[3] + 0.5,
        "the selected box is inside the viewport: {cell:?} in {viewport:?}"
    );
}

#[test]
fn one_delete_press_removes_the_selected_file_and_leaves_the_disk_alone() {
    let dir = tempfile::tempdir().unwrap();
    let paths = files(dir.path(), 3);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths.clone());
    press(&mut runtime, Action::MoveRight);

    press(&mut runtime, Action::Delete);

    let left: Vec<_> = runtime
        .state
        .import_items
        .iter()
        .map(|item| item.file.clone().unwrap())
        .collect();
    assert_eq!(
        left,
        [paths[0].clone(), paths[2].clone()],
        "one press, one file"
    );
    assert!(paths[1].exists(), "the removed file stays on disk");
    assert_eq!(runtime.state.selected, 1, "the next file is selected");

    press(&mut runtime, Action::MoveRight);
    press(&mut runtime, Action::Delete);
    assert_eq!(runtime.state.import_items.len(), 1);
    assert_eq!(runtime.state.selected, 0, "clamped after removing the last");
    assert!(
        runtime.find(&grid::box_key(&queued(&runtime, 0))).is_some(),
        "the grid shows what is left"
    );
    assert!(
        runtime.state.library.as_ref().unwrap().entries().is_empty(),
        "nothing was imported"
    );
    for path in &paths {
        assert!(path.exists(), "{path:?} is untouched");
    }
}

#[test]
fn escape_returns_to_the_previous_view_without_importing() {
    let dir = tempfile::tempdir().unwrap();
    let library_dir = dir.path().join("library");
    fs::create_dir_all(&library_dir).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("home.gif")).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("other.gif")).unwrap();
    fs::copy(fixture("square.gif"), library_dir.join("third.gif")).unwrap();
    let mut runtime = render(start(dir.path()));
    press(&mut runtime, Action::MoveRight);
    assert_eq!(runtime.state.selected, 1);
    open_import(&mut runtime);
    drop_paths(&mut runtime, files(dir.path(), 3));
    press(&mut runtime, Action::MoveRight);
    press(&mut runtime, Action::MoveRight);

    press(&mut runtime, Action::Quit);

    assert_eq!(runtime.state.mode, Mode::Home, "Escape goes back home");
    assert!(
        !runtime.state.quit_requested,
        "Escape in import does not quit"
    );
    assert_eq!(runtime.state.selected, 1, "the home selection is kept");
    let library = runtime.state.library.as_ref().unwrap();
    assert_eq!(library.entries().len(), 3, "the library is untouched");
    assert_eq!(
        fs::read_dir(library.dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .count(),
        4,
        "only the original media files and manifest exist"
    );
}

#[test]
fn escape_from_an_import_opened_in_search_returns_to_search() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    runtime.update(|state, _| {
        state.mode = Mode::Search;
        state.query = rune::TextEdit::new("cats");
        state.search_query = "cats".to_string();
    });
    advance(&mut runtime, 2);
    open_import(&mut runtime);

    press(&mut runtime, Action::Quit);

    assert_eq!(runtime.state.mode, Mode::Search, "the search view returns");
}

#[test]
fn a_rebound_quit_leaves_the_import_screen_and_escape_no_longer_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = start(dir.path());
    state
        .config
        .keybinds
        .set(Action::Quit, vec![Combo::parse("q").unwrap()]);
    let mut runtime = render(state);
    open_import(&mut runtime);

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    advance(&mut runtime, 2);
    assert_eq!(runtime.state.mode, Mode::Import, "Escape is no longer back");

    press(&mut runtime, Action::Quit);
    assert_eq!(runtime.state.mode, Mode::Home, "the rebound quit goes back");
    assert!(!runtime.state.quit_requested);
}

#[test]
fn the_import_grid_never_pages_the_hidden_search_results() {
    let dir = tempfile::tempdir().unwrap();
    let source = Rc::new(FakeSource::default());
    let mut runtime = render(start_with(dir.path(), source.clone()));
    runtime.update(|state, _| {
        state.mode = Mode::Search;
        state.query = rune::TextEdit::new("cats");
        state.search_query = "cats".to_string();
        state.items = vec![GifResult {
            id: "x".into(),
            title: "x".into(),
            ..GifResult::default()
        }];
        state.page = 1;
    });
    advance(&mut runtime, 2);
    // Only now is there a next page: the result cell already showed, so it asks for none.
    runtime.update(|state, _| state.has_next = true);
    advance(&mut runtime, 2);
    open_import(&mut runtime);
    let searches = source.searches.get();

    drop_paths(&mut runtime, files(dir.path(), 1));
    advance(&mut runtime, 4);

    assert_eq!(
        source.searches.get(),
        searches,
        "no page loads while importing"
    );
}

#[test]
fn a_long_file_list_stays_inside_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let paths = files(dir.path(), 50);
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    drop_paths(&mut runtime, paths);
    // `presented` samples the spring from the home layout, whose footer can wrap to two lines.
    advance(&mut runtime, 60);

    let list = rect(&runtime, "import-grid");
    let footer = rect(&runtime, "footer");
    assert!(
        list[1] + list[3] <= footer[1] + 0.5,
        "the grid ends above the footer: {list:?} vs {footer:?}"
    );
    let last = queued(&runtime, 49);
    assert!(
        runtime.find(&grid::box_key(&last)).is_some(),
        "all cells are built and scrollable"
    );
}

#[test]
fn the_import_footer_hides_bindings_that_do_not_apply() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = render(start(dir.path()));
    open_import(&mut runtime);
    let hints = element(&runtime, "footer-hints")
        .text
        .expect("footer hints");
    let keybinds = &runtime.state.config.keybinds;

    for action in [Action::Copy, Action::Import, Action::FocusSearch] {
        let combo = keybinds.get(action)[0].render();
        assert!(
            !hints.contains(&format!("[{combo}]")),
            "{} does not apply while importing: {hints:?}",
            action.name()
        );
    }
}
