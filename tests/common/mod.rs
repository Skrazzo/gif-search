//! Helpers shared by the integration test binaries (`mod common;`).
#![allow(dead_code)] // each test binary uses a different subset

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gif_search::app::{self, AppState, Mode, StartOptions, view};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::config::DEFAULT_GRID_MIN_SIDE;
use gif_search::keybinds::{Action, Combo, ComboKey};
use gif_search::klipy::{GifResult, GifSource, KlipyError, Media, Page};
use gif_search::library::Library;
use gif_search::requirements::{Env as RequirementsEnv, Os, Session};
use gif_search::ui::grid;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
use tempfile::TempDir;

/// A committed file under `tests/fixtures/`.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// A scratch `config.toml` holding `contents`; keep the `TempDir` alive while using the path.
pub fn config_file(contents: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, contents).unwrap();
    (dir, path)
}

/// An environment with no variables set.
pub fn no_env(_: &str) -> Option<String> {
    None
}

/// A Wayland Linux whose `/usr/bin` has every tool.
pub fn requirements() -> RequirementsEnv {
    RequirementsEnv {
        os: Os::Linux,
        session: Session::Wayland,
        path: vec![PathBuf::from("/usr/bin")],
        is_executable: Box::new(|_| true),
    }
}

/// The app started on home over `library`: `dir/config.toml` holds a test API key and `HOME`
/// is `dir`.
pub fn start(
    dir: &Path,
    library: Library,
    source: Rc<dyn GifSource>,
    runner: Option<Arc<dyn CommandRunner + Send + Sync>>,
) -> AppState {
    let config = dir.join("config.toml");
    fs::write(&config, "api_key = \"test-key\"\n").unwrap();
    let home = dir.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "HOME").then(|| home.clone());
    let requirements = requirements();

    app::start(StartOptions {
        config_path: &config,
        display_height: None,
        env: &env,
        requirements: &requirements,
        command: gif_search::cli::Command::Home,
        source: Some(source),
        library: Some(library),
        clipboard: None,
        runner,
        copy_once_dir: None,
        clock: None,
    })
}

/// A runtime over `state` with the app's media, key and poll hooks, after two frames.
pub fn render(mut state: AppState) -> Runtime<AppState> {
    app::setup(&mut state, Arc::new(|| {}));
    let mut runtime = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
    runtime.on_key = Some(app::on_key);
    runtime.poll = Some(app::poll);
    runtime.frame(0.0);
    runtime.frame(1.0 / 60.0);
    runtime
}

pub fn advance(runtime: &mut Runtime<AppState>, frames: usize) {
    for _ in 0..frames {
        runtime.frame(1.0 / 60.0);
    }
}

/// The key event a configured combo matches.
pub fn key_event(combo: &Combo) -> KeyEvent {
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

/// Presses `action`'s first configured binding, then advances `frames` frames.
pub fn press(runtime: &mut Runtime<AppState>, action: Action, frames: usize) {
    let combo = runtime.state.config.keybinds.get(action)[0].clone();
    runtime.key(key_event(&combo));
    advance(runtime, frames);
}

/// Opens the import screen through its configured binding.
pub fn open_import(runtime: &mut Runtime<AppState>) {
    press(runtime, Action::Import, 2);
    assert_eq!(runtime.state.mode, Mode::Import);
}

/// Clicks the centre of `key`, then advances two frames.
pub fn click(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("{key} exists"));
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    advance(runtime, 2);
}

pub fn element(runtime: &Runtime<AppState>, key: &str) -> ElementInfo {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("element {key:?} exists"))
}

/// The presented `[x, y, w, h]` of `key`.
pub fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
    runtime
        .presented(key)
        .unwrap_or_else(|| panic!("{key} exists"))
        .0
}

#[track_caller]
pub fn assert_square_size([_, _, width, height]: [f32; 4], side: f32) {
    assert!(
        (width - side).abs() < 0.01 && (height - side).abs() < 0.01,
        "expected a {side}-point square, got {width} × {height}"
    );
}

pub fn footer_text(runtime: &Runtime<AppState>) -> String {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("footer-hints"))
        .and_then(|element| element.text)
        .expect("footer hints exist")
}

/// The sorted grid cell keys, without their `-image` children.
pub fn cell_keys(runtime: &Runtime<AppState>) -> Vec<String> {
    let mut keys: Vec<String> = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("cell-") && !key.ends_with("-image"))
        .collect();
    keys.sort();
    keys
}

/// The cell image side at the default window width, the size the view decodes at.
pub fn image_side() -> f32 {
    grid::image_side(app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE)
}

/// A remote search result whose copy tier is a 320×200 GIF.
pub fn search_result(id: &str) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: id.to_string(),
        copy: Media {
            url: format!("https://example.test/{id}.gif"),
            width: 320,
            height: 200,
            ..Default::default()
        },
        ..GifResult::default()
    }
}

/// A source that records each search query and finds nothing.
#[derive(Default)]
pub struct QuerySource {
    pub calls: RefCell<Vec<String>>,
}

impl GifSource for QuerySource {
    fn search(&self, query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        self.calls.borrow_mut().push(query.to_string());
        Ok(Page::default())
    }
}

/// A source whose downloads are recorded and all get one canned response.
pub struct DownloadSource {
    pub downloads: RefCell<Vec<String>>,
    response: RefCell<Result<Vec<u8>, KlipyError>>,
}

impl DownloadSource {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Ok(bytes)),
        }
    }

    pub fn failing(error: KlipyError) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Err(error)),
        }
    }
}

impl GifSource for DownloadSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.downloads.borrow_mut().push(url.to_string());
        self.response.borrow().clone()
    }
}

/// What one fake `magick` call does.
#[derive(Clone)]
pub enum ActionKind {
    /// Writes these bytes to the last argument, the output path.
    Write(Vec<u8>),
    Fail(CommandError),
}

/// A fake ImageMagick, `Send + Sync` so the app can hold it.
pub struct TestRunner {
    pub calls: Mutex<Vec<(String, Vec<String>)>>,
    /// The timeout each call was given, in call order.
    pub timeouts: Mutex<Vec<Duration>>,
    /// One action per call; the last one repeats.
    actions: Mutex<VecDeque<ActionKind>>,
}

impl TestRunner {
    pub fn new(action: ActionKind) -> Arc<Self> {
        Self::sequence(vec![action])
    }

    pub fn sequence(actions: Vec<ActionKind>) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
            actions: Mutex::new(actions.into()),
        })
    }

    pub fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for TestRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        _stdin: &[u8],
        timeout: Duration,
    ) -> Result<(), CommandError> {
        self.timeouts.lock().unwrap().push(timeout);
        self.calls
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec()));
        let action = {
            let mut actions = self.actions.lock().unwrap();
            if actions.len() > 1 {
                actions.pop_front().unwrap()
            } else {
                actions[0].clone()
            }
        };
        match action {
            ActionKind::Write(bytes) => {
                fs::write(args.last().expect("output path"), bytes).unwrap();
                Ok(())
            }
            ActionKind::Fail(error) => Err(error),
        }
    }
}

pub fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file under `dir`, recursively, in deterministic order.
pub fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(&current)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", current.display()));
        for entry in entries {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// `path` relative to the crate root, with `/` separators.
pub fn relative_to_manifest(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Replaces `//` and nested `/* */` comments with spaces, preserving line breaks and columns.
pub fn mask_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    let mut block_depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while index < chars.len() {
        let c = chars[index];
        let next = chars.get(index + 1).copied();

        if block_depth > 0 {
            if c == '*' && next == Some('/') {
                block_depth -= 1;
                out.push_str("  ");
                index += 2;
            } else if c == '/' && next == Some('*') {
                block_depth += 1;
                out.push_str("  ");
                index += 2;
            } else {
                out.push(if c == '\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }

        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }

        match (c, next) {
            ('/', Some('/')) => {
                while index < chars.len() && chars[index] != '\n' {
                    out.push(' ');
                    index += 1;
                }
            }
            ('/', Some('*')) => {
                block_depth = 1;
                out.push_str("  ");
                index += 2;
            }
            ('"', _) => {
                in_string = true;
                out.push(c);
                index += 1;
            }
            _ => {
                out.push(c);
                index += 1;
            }
        }
    }

    out
}
