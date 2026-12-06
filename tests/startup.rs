//! Startup order: args → config → requirements → API key → home/search.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gif_search::app::{self, AppState, Mode, StartOptions, view};
use gif_search::cli::{self, Command};
use gif_search::clipboard::{Clipboard, FakeClipboard};
use gif_search::command::{CommandRunner, SystemRunner};
use gif_search::config::DEFAULT_PER_PAGE;
use gif_search::klipy::{GifSource, KlipyError, Page};
use gif_search::library::Library;
use gif_search::requirements::{self, Env as RequirementsEnv, Os, Session};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use tempfile::TempDir;

#[derive(Default)]
struct FakeSource {
    calls: RefCell<Vec<(String, u32, u32)>>,
}

impl GifSource for FakeSource {
    fn search(&self, query: &str, page: u32, per_page: u32) -> Result<Page, KlipyError> {
        self.calls
            .borrow_mut()
            .push((query.to_string(), page, per_page));
        Ok(Page::default())
    }
}

fn requirement_env(tools: &[(&str, bool)]) -> RequirementsEnv {
    let entries: Vec<(PathBuf, bool)> = tools
        .iter()
        .map(|(name, executable)| (PathBuf::from("/usr/bin").join(name), *executable))
        .collect();
    RequirementsEnv {
        os: Os::Linux,
        session: Session::Wayland,
        path: vec![PathBuf::from("/usr/bin")],
        is_executable: Box::new(move |path| {
            entries
                .iter()
                .any(|(candidate, executable)| *executable && candidate == path)
        }),
    }
}

fn start(
    config_path: &Path,
    command: Command,
    tools: &[(&str, bool)],
    env_api_key: Option<&str>,
) -> (AppState, Rc<FakeSource>) {
    let fake = Rc::new(FakeSource::default());
    let source: Rc<dyn GifSource> = fake.clone();
    let requirements = requirement_env(tools);
    let home = config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .into_owned();
    let env = move |name: &str| match name {
        "KLIPY_API_KEY" => env_api_key.map(str::to_string),
        "HOME" => Some(home.clone()),
        _ => None,
    };

    let state = app::start(StartOptions {
        config_path,
        display_height: None,
        env: &env,
        requirements: &requirements,
        command,
        source: Some(source),
        library: None,
        clipboard: None,
        runner: None,
        copy_once_dir: None,
        clock: None,
    });
    (state, fake)
}

fn render(state: AppState) -> Runtime<AppState> {
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.frame(0.0);
    runtime
}

fn type_text(runtime: &mut Runtime<AppState>, text: &str) {
    runtime.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
}

fn press_enter(runtime: &mut Runtime<AppState>) {
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }
}

fn with_config(contents: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, contents).unwrap();
    (dir, path)
}

fn missing_config() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    (dir, path)
}

const OK_TOOLS: &[(&str, bool)] = &[("magick", true), ("wl-copy", true)];

#[test]
fn startup_focus_follows_the_config() {
    for (setting, expected) in [("false", "grid"), ("true", "search")] {
        let (_dir, path) = with_config(&format!(
            "api_key = \"test-key\"\nfocus_search_on_startup = {setting}\n"
        ));
        let (state, _) = start(&path, Command::Home, OK_TOOLS, None);
        assert_eq!(state.mode, Mode::Home);
        let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
        runtime.on_key = Some(app::on_key);
        runtime.poll = Some(app::poll);
        runtime.frame(0.0);
        runtime.frame(1.0 / 60.0);
        assert_eq!(
            runtime.presented_focus_key().as_deref(),
            Some(expected),
            "focus_search_on_startup = {setting}"
        );
    }
}

#[test]
fn an_empty_launch_search_keeps_the_search_box_focused() {
    let (_dir, path) = with_config("api_key = \"test-key\"\n");
    let (state, _) = start(&path, Command::Search("zzz".to_string()), OK_TOOLS, None);
    assert_eq!(state.mode, Mode::Search);
    assert!(state.items.is_empty(), "nothing matches");
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    assert_eq!(
        runtime.presented_focus_key().as_deref(),
        Some("search"),
        "an empty results page keeps the box for a retry"
    );
}

#[test]
fn version_flags_win_before_startup() {
    assert_eq!(cli::parse(["-v"]), Command::Version);
    assert_eq!(cli::parse(["--version"]), Command::Version);
}

#[test]
fn no_args_is_home_and_words_join_into_a_query() {
    assert_eq!(cli::parse(Vec::<String>::new()), Command::Home);
    assert_eq!(
        cli::parse(["cats", "and", "dogs"]),
        Command::Search("cats and dogs".to_string())
    );
}

#[test]
fn a_missing_key_shows_the_api_key_modal_and_not_the_home_screen() {
    let (_dir, path) = missing_config();

    let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);

    assert_eq!(state.mode, Mode::ApiKeyModal);
    assert!(state.modal.is_some(), "modal is prepared");
    let runtime = render(state);
    assert!(runtime.find("modal-card").is_some());
    assert!(runtime.find("modal-input").is_some());
    assert!(runtime.find("grid").is_none(), "home is not reachable");
    assert!(runtime.find("search").is_none());
}

#[test]
fn a_key_from_the_environment_or_the_file_skips_the_modal() {
    let (_dir, from_file) = with_config("api_key = \"file-key\"\n");
    let (file_state, _) = start(&from_file, Command::Home, OK_TOOLS, None);
    assert_eq!(file_state.mode, Mode::Home);
    assert!(file_state.modal.is_none());
    assert_eq!(file_state.config.api_key.as_deref(), Some("file-key"));

    let (_dir, from_env) = missing_config();
    let (env_state, _) = start(&from_env, Command::Home, OK_TOOLS, Some("env-key"));
    assert_eq!(env_state.mode, Mode::Home);
    assert!(env_state.modal.is_none());
    assert_eq!(env_state.config.api_key.as_deref(), Some("env-key"));
}

#[test]
fn startup_seeds_the_thumbnail_minimum_from_display_height() {
    let requirements = requirement_env(OK_TOOLS);
    for (height, expected) in [(1080.0, 188), (1440.0, 250), (2160.0, 375)] {
        let (dir, path) = missing_config();
        let start = |display_height| {
            app::start(StartOptions {
                config_path: &path,
                display_height: Some(display_height),
                env: &|_| None,
                requirements: &requirements,
                command: Command::Home,
                source: None,
                library: Some(Library::open(dir.path().join("library")).unwrap()),
                clipboard: None,
                runner: None,
                copy_once_dir: None,
                clock: None,
            })
        };
        assert_eq!(start(height).config.grid_min_side, expected);
        assert_eq!(start(720.0).config.grid_min_side, expected);
    }
}

#[test]
fn start_wires_the_injected_clipboard_runner_clock_and_copy_once_dir() {
    let (dir, path) = with_config("api_key = \"test-key\"\n");
    let requirements = requirement_env(OK_TOOLS);
    let home = dir.path().to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let library = Library::open(dir.path().join("library")).unwrap();
    let clipboard = Rc::new(FakeClipboard::new());
    let runner: Arc<dyn CommandRunner + Send + Sync> = Arc::new(SystemRunner);
    let copy_once = dir.path().join("copy-once");

    let state = app::start(StartOptions {
        config_path: &path,
        display_height: None,
        env: &env,
        requirements: &requirements,
        command: Command::Home,
        source: Some(Rc::new(FakeSource::default()) as Rc<dyn GifSource>),
        library: Some(library),
        clipboard: Some(clipboard.clone()),
        runner: Some(runner.clone()),
        copy_once_dir: Some(copy_once.clone()),
        clock: Some(Rc::new(|| 42)),
    });

    assert!(Rc::ptr_eq(
        &state.clipboard,
        &(clipboard as Rc<dyn Clipboard>)
    ));
    assert!(Arc::ptr_eq(&state.runner, &runner));
    assert_eq!(state.copy_once_dir, copy_once);
    assert_eq!((state.clock)(), 42, "the injected clock is used");
}

#[test]
fn submitting_the_key_writes_it_and_leaves_the_modal_without_a_request() {
    let (_dir, path) = missing_config();
    let (state, fake) = start(&path, Command::Home, OK_TOOLS, None);
    let mut runtime = render(state);

    type_text(&mut runtime, "new-key");
    press_enter(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(runtime.state.modal.is_none());
    assert_eq!(runtime.state.config.api_key.as_deref(), Some("new-key"));
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("api_key = \"new-key\""),
        "key persisted:\n{text}"
    );
    assert!(fake.calls.borrow().is_empty(), "no HTTP during key entry");
    assert!(runtime.find("search").is_some(), "home screen is up");
    let injected: Rc<dyn GifSource> = fake.clone();
    assert!(
        Rc::ptr_eq(&injected, &runtime.state.source),
        "saving a key must not replace the injected source"
    );
    assert!(runtime.state.source_injected);
    assert!(runtime.state.source_ready);
}

#[test]
fn saving_the_key_finishes_the_rest_of_first_run_startup() {
    let (dir, path) = missing_config();
    let requirements = requirement_env(OK_TOOLS);
    let home = dir.path().to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let library = Library::open(dir.path().join("library")).unwrap();

    let state = app::start(StartOptions {
        config_path: &path,
        display_height: None,
        env: &env,
        requirements: &requirements,
        command: Command::Home,
        source: None,
        library: Some(library),
        clipboard: None,
        runner: None,
        copy_once_dir: None,
        clock: None,
    });
    assert_eq!(state.mode, Mode::ApiKeyModal);
    assert!(
        state.library.is_some(),
        "the library is ready before the key modal"
    );

    let mut runtime = render(state);
    type_text(&mut runtime, "new-key");
    press_enter(&mut runtime);

    assert_eq!(runtime.state.mode, Mode::Home);
    assert!(
        runtime.state.library.is_some(),
        "saving the first key must finish startup"
    );
    assert!(!runtime.state.source_injected);
    assert!(
        runtime.state.source_ready,
        "the saved key installs the HTTP source"
    );
}

#[test]
fn a_missing_requirement_blocks_with_a_modal_listing_the_tool() {
    let (_dir, path) = missing_config();

    let (state, fake) = start(&path, Command::Home, &[("wl-copy", true)], None);

    assert_eq!(state.mode, Mode::ErrorModal);
    let message = state
        .modal
        .as_ref()
        .map(|modal| modal.message.clone())
        .expect("requirement modal");
    assert!(message.contains("magick"), "lists the tool: {message}");
    let runtime = render(state);
    let shown = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("modal-message"))
        .and_then(|element| element.text)
        .expect("modal message rendered");
    assert!(shown.contains("magick"));
    assert!(runtime.find("search").is_none(), "app does not proceed");
    assert!(fake.calls.borrow().is_empty());
}

#[test]
fn a_query_on_launch_searches_page_one_with_the_configured_page_size() {
    let (_dir, path) = with_config("api_key = \"file-key\"\n");

    let (state, fake) = start(
        &path,
        Command::Search("cats and dogs".to_string()),
        OK_TOOLS,
        None,
    );

    assert_eq!(state.mode, Mode::Search);
    assert_eq!(
        *fake.calls.borrow(),
        [("cats and dogs".to_string(), 1, DEFAULT_PER_PAGE)]
    );
}

#[test]
fn escape_does_not_dismiss_the_api_key_modal() {
    let (_dir, path) = missing_config();
    let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);
    let mut runtime = render(state);

    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(runtime.state.mode, Mode::ApiKeyModal);
    assert!(runtime.find("modal-card").is_some(), "the modal stays up");
}

#[test]
fn a_config_error_modal_names_the_file_and_the_problem() {
    for (contents, problem) in [
        ("per_page = \"24\"\n", "per_page"),
        ("[colors]\naccent = \"red\"\n", "accent"),
        ("[keybinds]\ncopy = \"hyper+enter\"\n", "hyper"),
        ("[keybinds]\nfly = \"f\"\n", "fly"),
        ("[keybinds]\ncopy = \"x\"\ncopy_once = \"x\"\n", "copy_once"),
    ] {
        let (_dir, path) = with_config(contents);

        let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);

        assert_eq!(state.mode, Mode::ErrorModal);
        let modal = state.modal.as_ref().expect("config error modal");
        assert_eq!(modal.title, "Config error");
        // The wording around the two facts is free; the file and the problem must both show.
        assert!(
            modal.message.contains(&path.display().to_string()),
            "names the file: {:?}",
            modal.message
        );
        assert!(
            modal.message.contains(problem),
            "names the problem: {:?}",
            modal.message
        );
    }
}

#[test]
fn a_config_error_blocks_startup_before_the_home_screen() {
    for contents in [
        "per_page = = 24\n",
        "[colors]\naccent = \"red\"\n",
        "[keybinds]\ncopy = \"x\"\ncopy_once = \"x\"\n",
    ] {
        let (_dir, path) = with_config(contents);

        let (state, fake) = start(&path, Command::Home, OK_TOOLS, None);

        assert_eq!(state.mode, Mode::ErrorModal, "{contents:?}");
        let runtime = render(state);
        assert!(runtime.find("modal-card").is_some(), "{contents:?}");
        assert!(runtime.find("search").is_none(), "{contents:?}");
        assert!(runtime.find("grid").is_none(), "{contents:?}");
        assert!(fake.calls.borrow().is_empty());
    }
}

#[test]
fn a_config_path_that_cannot_be_read_blocks_startup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::create_dir(&path).unwrap();

    let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);

    assert_eq!(state.mode, Mode::ErrorModal);
    let modal = state.modal.as_ref().expect("config error modal");
    assert_eq!(modal.title, "Config error");
    assert!(
        modal.message.contains(&path.display().to_string()),
        "names the file: {:?}",
        modal.message
    );
    assert!(render(state).find("search").is_none());
}

#[test]
fn an_invalid_library_path_blocks_startup_without_falling_back_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not-a-directory");
    fs::write(&file, b"x").unwrap();
    for library_path in ["relative/library".to_string(), file.display().to_string()] {
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            format!("api_key = \"file-key\"\nlibrary_path = {library_path:?}\n"),
        )
        .unwrap();

        let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);

        assert_eq!(state.mode, Mode::ErrorModal, "{library_path}");
        let modal = state.modal.as_ref().expect("library error modal");
        assert_eq!(modal.title, "Library error");
        assert!(
            modal.message.contains(&library_path),
            "names the value: {:?}",
            modal.message
        );
        assert!(state.library.is_none(), "{library_path}");
        // `start` passes the config directory as HOME and no XDG_STATE_HOME.
        assert!(
            !dir.path().join(".local").exists(),
            "the default library directory is never created"
        );
        assert!(render(state).find("search").is_none());
    }
}

#[test]
fn the_api_key_modal_link_opens_the_klipy_key_page() {
    let (_dir, path) = missing_config();
    let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);
    let mut runtime = render(state);

    let (x, y) = runtime
        .find("modal-link")
        .expect("the key modal has a link");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    for _ in 0..2 {
        runtime.frame(1.0 / 60.0);
    }

    assert_eq!(
        runtime.take_url_requests(),
        ["https://partner.klipy.com/api-keys"]
    );
}

#[test]
fn every_missing_requirement_is_listed_with_its_install_hint() {
    let (_dir, path) = missing_config();
    let missing = requirements::check(&requirement_env(&[])).unwrap_err();
    assert!(missing.len() > 1, "the setup misses more than one tool");

    let (state, _fake) = start(&path, Command::Home, &[], None);

    assert_eq!(state.mode, Mode::ErrorModal);
    let message = state
        .modal
        .as_ref()
        .expect("requirement modal")
        .message
        .clone();
    for tool in missing {
        assert!(
            message
                .lines()
                .any(|line| line.contains(tool.name) && line.contains(tool.hint)),
            "{} is listed with its hint: {message}",
            tool.name
        );
    }
}

#[test]
fn copy_once_files_default_to_the_system_temp_directory() {
    let (_dir, path) = with_config("api_key = \"file-key\"\n");

    let (state, _fake) = start(&path, Command::Home, OK_TOOLS, None);

    assert_eq!(state.copy_once_dir, std::env::temp_dir().join("gif-search"));
}
