//! Startup scan: self-healing the manifest and feeding the home grid from the library.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gif_search::app::{self, AppState, StartOptions, view};
use gif_search::klipy::{EmptySource, GifSource};
use gif_search::library::manifest::{Kind, MANIFEST_NAME, Manifest};
use gif_search::library::{self, Library};
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use rune::{Env, Runtime};
use tempfile::TempDir;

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

fn library_in(dir: &Path) -> Library {
    let mut library = Library::open(dir).unwrap();
    library.scan().unwrap();
    library
}

fn start(config_dir: &Path, library: Library) -> AppState {
    let config_path = config_dir.join("config.toml");
    fs::write(&config_path, "api_key = \"test-key\"\n").unwrap();
    let home = config_dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();
    let source: Rc<dyn GifSource> = Rc::new(EmptySource);

    app::start(StartOptions {
        config_path: &config_path,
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

fn render(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

fn cell_keys(runtime: &Runtime<AppState>) -> Vec<String> {
    let mut keys: Vec<String> = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("cell-") && !key.ends_with("-image"))
        .collect();
    keys.sort();
    keys
}

fn write_gif(path: &Path) {
    fs::write(path, fs::read(fixture("square.gif")).unwrap()).unwrap();
}

fn set_mtime(path: &Path, seconds: u64) {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(time))
        .unwrap();
}

#[test]
fn an_empty_library_shows_the_focused_grid_and_hints() {
    let config = tempfile::tempdir().unwrap();
    let library_dir = tempfile::tempdir().unwrap();
    let library = library_in(library_dir.path());

    let runtime = render(start(config.path(), library));

    assert!(runtime.state.items.is_empty());
    assert_eq!(runtime.presented_focus_key().as_deref(), Some("grid"));
    assert!(
        runtime
            .elements()
            .into_iter()
            .any(|element| element.key.as_deref() == Some("footer-hints"))
    );
}

#[test]
fn dot_and_temp_files_are_ignored_by_the_scan() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("visible.gif"));
    write_gif(&dir.path().join(".hidden.gif"));
    write_gif(&dir.path().join(".gif-search-1.0.compressed.gif"));
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    let ids: Vec<&str> = state.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["visible"]);
}

#[test]
fn a_gif_copied_in_outside_the_app_appears_at_the_front() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("later.gif"));
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    assert_eq!(state.items[0].id, "later");
    assert_eq!(
        state.items[0].file.as_deref(),
        Some(dir.path().join("later.gif").as_path())
    );
}

#[test]
fn gif_and_webp_of_one_id_are_two_independent_cells() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture("square.gif"), dir.path().join("pair.gif")).unwrap();
    fs::copy(fixture("still.webp"), dir.path().join("pair.webp")).unwrap();
    let library = library_in(dir.path());

    let runtime = render(start(config.path(), library));

    assert_eq!(runtime.state.items.len(), 2);
    let keys = cell_keys(&runtime);
    assert!(keys.contains(&"cell-pair-gif".to_string()), "{keys:?}");
    assert!(keys.contains(&"cell-pair-webp".to_string()), "{keys:?}");
}

#[test]
fn zero_byte_and_unknown_files_are_ignored() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("empty.gif"), b"").unwrap();
    fs::write(dir.path().join("random.bin"), b"not media").unwrap();
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    assert!(state.items.is_empty(), "{:?}", state.items.len());
}

#[test]
fn a_manifest_entry_whose_file_vanished_is_dropped() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut library = Library::open(dir.path()).unwrap();
    let entry = library
        .add_bytes(
            "gone",
            "Gone",
            Kind::Gif,
            10,
            10,
            library::Source::Import,
            1,
            b"bytes",
        )
        .unwrap();
    fs::remove_file(library.path_for(&entry)).unwrap();

    let library = library_in(dir.path());
    let state = start(config.path(), library);

    assert!(state.items.is_empty());
    let reloaded = Manifest::load(&dir.path().join(MANIFEST_NAME)).unwrap();
    assert!(reloaded.entries.is_empty());
}

#[test]
fn recency_orders_by_mtime_and_equal_timestamps_by_filename() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("alpha.gif"));
    write_gif(&dir.path().join("beta.gif"));
    write_gif(&dir.path().join("gamma.gif"));
    set_mtime(&dir.path().join("alpha.gif"), 100);
    set_mtime(&dir.path().join("beta.gif"), 200);
    set_mtime(&dir.path().join("gamma.gif"), 200);
    let library = library_in(dir.path());

    let state = start(config.path(), library);

    let ids: Vec<&str> = state.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["beta", "gamma", "alpha"]);
}

#[test]
fn home_urls_are_percent_encoded_file_urls() {
    let config = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("Seafile").join("My Gifs");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a cat.gif");
    write_gif(&path);
    let library = library_in(&dir);

    let state = start(config.path(), library);

    let url = state.items[0].thumb.url.clone();
    assert_eq!(url, library::file_url(&path));
    assert!(url.starts_with("file://"));
    assert!(url.contains("%20"), "{url}");
    assert!(!url.contains(' '), "{url}");
}

#[test]
fn the_grid_grows_by_one_cell_for_each_library_entry() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_gif(&dir.path().join("one.gif"));
    let first = render(start(config.path(), library_in(dir.path())));
    assert_eq!(cell_keys(&first).len(), 1);

    write_gif(&dir.path().join("two.gif"));
    let second = render(start(config.path(), library_in(dir.path())));

    assert_eq!(cell_keys(&second).len(), 2);
}

#[test]
fn selection_clamps_when_the_list_shrinks() {
    let config = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.gif", "b.gif", "c.gif"] {
        write_gif(&dir.path().join(name));
    }
    let mut runtime = render(start(config.path(), library_in(dir.path())));
    assert_eq!(runtime.state.items.len(), 3);

    runtime.update(|state, _| state.selected = 10);
    runtime.frame(1.0 / 60.0);

    assert_eq!(runtime.state.selected, 2);
}
