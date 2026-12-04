//! App state, startup order and the root view.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::tok::type_;
use rune::{Cx, El, ImageCache, TextEdit, Tx, col, el, text_input};

use crate::cli::{self, Command};
use crate::clipboard::{Clipboard, EmptyClipboard, SystemClipboard};
use crate::command::{CommandRunner, SystemRunner};
use crate::config::{self, Config};
use crate::keybinds::Action;
use crate::klipy::{EmptySource, GifResult, GifSource, HttpSource, Media};
use crate::library::{self, Entry, Kind, Library, paths};
use crate::requirements;
use crate::ui::modal::{self, Modal, ModalAction};
use crate::ui::{footer, grid};

const API_KEY_URL: &str = "https://partner.klipy.com/api-keys";

/// The window size the app opens with; tests use the same source.
pub const WINDOW_SIZE: (f32, f32) = (1040.0, 720.0);

pub const STATUS_COPYING_GIF: &str = "Copying GIF…";
pub const STATUS_GIF_COPIED: &str = "GIF copied";
pub const STATUS_GIF_COPIED_ONCE: &str = "GIF copied · not saved";
pub const STATUS_CREATING_IMAGE: &str = "Creating image…";
pub const STATUS_IMAGE_COPIED: &str = "Image copied";
pub const STATUS_IMAGE_COPIED_ONCE: &str = "Image copied · not saved";
pub const STATUS_IMAGE_FAILED: &str = "Could not create image";

/// Which screen or blocking state the app is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Home,
    Search,
    ApiKeyModal,
    ErrorModal,
}

/// One queued search request, executed by `poll` on a later frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub query: String,
    pub page: u32,
    pub generation: u64,
}

/// One queued copy, executed by `poll` on a later frame so its status paints first.
#[derive(Clone, Debug)]
pub struct CopyRequest {
    pub item: GifResult,
    pub once: bool,
    pub image: bool,
}

/// All app state.
pub struct AppState {
    pub config: Config,
    pub config_path: PathBuf,
    pub query: TextEdit,
    pub mode: Mode,
    pub items: Vec<GifResult>,
    pub has_next: bool,
    pub selected: usize,
    pub status: Option<String>,
    /// Wall-clock time (seconds) at which the status message reverts to hints.
    pub status_until: f64,
    /// Measured grid content width, updated by a layout watcher.
    pub grid_width: f32,
    pub generation: u64,
    pub source: Rc<dyn GifSource>,
    pub modal: Option<Modal>,
    /// The command to run once a blocking modal is resolved.
    pub pending: Option<Command>,
    /// The query whose results are currently shown (pagination uses it).
    pub search_query: String,
    /// The last page loaded for `search_query`.
    pub page: u32,
    /// At most one request is in flight/queued.
    pub request: Option<Request>,
    /// Frames to wait before running `request`, so the loading status paints first.
    pub request_cooldown: u8,
    /// Whether the initial search-box focus still has to be applied.
    pub initial_focus: bool,
    /// Escape on the grid asked the window to close.
    pub quit_requested: bool,
    /// Decodes and animates grid media; set by [`setup`] (also usable from headless tests).
    pub images: Option<ImageCache>,
    /// The opened library backing the home screen.
    pub library: Option<Library>,
    pub clipboard: Rc<dyn Clipboard>,
    pub runner: Rc<dyn CommandRunner>,
    /// `<tmp>/gif-search` by default; copy-once must survive the app process.
    pub copy_once_dir: PathBuf,
    /// Wall-clock milliseconds for manifest timestamps; tests inject a fixed clock.
    pub clock: Rc<dyn Fn() -> u64>,
    pub copy_request: Option<CopyRequest>,
    pub copy_cooldown: u8,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            config: Config::default(),
            config_path: PathBuf::new(),
            query: TextEdit::new(""),
            mode: Mode::Home,
            items: Vec::new(),
            has_next: false,
            selected: 0,
            status: None,
            status_until: 0.0,
            grid_width: 1040.0,
            generation: 0,
            source: Rc::new(EmptySource),
            modal: None,
            pending: None,
            search_query: String::new(),
            page: 0,
            request: None,
            request_cooldown: 0,
            initial_focus: true,
            quit_requested: false,
            images: None,
            library: None,
            clipboard: Rc::new(EmptyClipboard),
            runner: Rc::new(SystemRunner),
            copy_once_dir: std::env::temp_dir().join("gif-search"),
            clock: Rc::new(now_millis),
            copy_request: None,
            copy_cooldown: 0,
        }
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// `AppSpec::setup`: create the image cache with Rune's waker. Tests call it directly with a
/// no-op waker before building a `Runtime`.
pub fn setup(state: &mut AppState, waker: rune::Waker) {
    if state.images.is_none() {
        state.images = Some(ImageCache::new(waker));
    }
}

/// Everything startup needs, injected so tests never touch the real system.
pub struct StartOptions<'a> {
    pub config_path: &'a Path,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub requirements: &'a requirements::Env,
    pub command: Command,
    /// `None` builds the real HTTP client once the config (and key) is loaded.
    pub source: Option<Rc<dyn GifSource>>,
    /// `None` resolves the configured/default directory; tests pass an opened temp library.
    pub library: Option<Library>,
    pub clipboard: Option<Rc<dyn Clipboard>>,
    pub runner: Option<Rc<dyn CommandRunner>>,
    pub copy_once_dir: Option<PathBuf>,
    pub clock: Option<Rc<dyn Fn() -> u64>>,
}

/// Runs the startup order exactly: config load/seed → requirements → API key → home/search.
pub fn start(options: StartOptions<'_>) -> AppState {
    let injected_source = options.source.is_some();
    let runner = options
        .runner
        .unwrap_or_else(|| Rc::new(SystemRunner) as Rc<dyn CommandRunner>);
    let clipboard = options.clipboard.unwrap_or_else(|| {
        Rc::new(SystemClipboard::new(
            options.requirements.os,
            options.requirements.session,
            runner.clone(),
        )) as Rc<dyn Clipboard>
    });
    let mut state = AppState {
        config_path: options.config_path.to_path_buf(),
        source: options
            .source
            .unwrap_or_else(|| Rc::new(EmptySource) as Rc<dyn GifSource>),
        runner,
        clipboard,
        copy_once_dir: options
            .copy_once_dir
            .unwrap_or_else(|| std::env::temp_dir().join("gif-search")),
        clock: options.clock.unwrap_or_else(|| Rc::new(now_millis)),
        ..AppState::default()
    };

    match Config::load_with_env(options.config_path, options.env) {
        Ok(config) => state.config = config,
        Err(error) => {
            state.mode = Mode::ErrorModal;
            state.modal = Some(Modal::new("Config error", error.to_string()).with_primary("Quit"));
            return state;
        }
    }

    if let Err(missing) = requirements::check(options.requirements) {
        let message = missing
            .iter()
            .map(|tool| format!("{} — {}", tool.name, tool.hint))
            .collect::<Vec<_>>()
            .join("\n");
        state.mode = Mode::ErrorModal;
        state.modal = Some(Modal::new("Missing requirements", message).with_primary("Quit"));
        return state;
    }

    if state.config.api_key.is_none() {
        state.mode = Mode::ApiKeyModal;
        state.pending = Some(options.command);
        state.modal = Some(api_key_modal());
        return state;
    }

    if !injected_source && let Some(key) = state.config.api_key.clone() {
        state.source = Rc::new(HttpSource::new(key));
    }

    let mut library = match options.library {
        Some(library) => library,
        None => {
            let dir = match paths::resolve(state.config.library_path.as_deref(), options.env) {
                Ok(dir) => dir,
                Err(error) => {
                    state.mode = Mode::ErrorModal;
                    state.modal = Some(error_modal("Library error", error.to_string()));
                    return state;
                }
            };
            match Library::open(dir) {
                Ok(library) => library,
                Err(error) => {
                    state.mode = Mode::ErrorModal;
                    state.modal = Some(error_modal("Library error", error.to_string()));
                    return state;
                }
            }
        }
    };

    if let Err(error) = library.scan() {
        state.mode = Mode::ErrorModal;
        state.modal = Some(error_modal("Library error", error.to_string()));
        return state;
    }

    state.items = home_items(&library);
    state.library = Some(library);
    proceed(&mut state, options.command);
    state
}

fn home_items(library: &Library) -> Vec<GifResult> {
    library
        .entries()
        .iter()
        .map(|entry| entry_result(library, entry))
        .collect()
}

fn entry_result(library: &Library, entry: &Entry) -> GifResult {
    let path = library.path_for(entry);
    let url = library.url(entry);
    GifResult {
        id: entry.id.clone(),
        title: entry.title.clone(),
        thumb: Media {
            url: url.clone(),
            width: entry.width,
            height: entry.height,
        },
        copy: Media {
            url,
            width: entry.width,
            height: entry.height,
        },
        file: Some(path),
        kind: Some(entry.kind),
        thumb_bytes: None,
    }
}

/// Rebuilds the home grid from the library manifest (after leaving search mode or a filter).
pub fn refresh_home(state: &mut AppState) {
    if let Some(library) = &state.library {
        state.items = home_items(library);
    }
}

/// Boots with the real environment, for `main`.
pub fn boot(command: Command) -> AppState {
    let config_path = config::default_path();
    let env = |name: &str| std::env::var(name).ok();
    let requirements = requirements::Env::detect();

    start(StartOptions {
        config_path: &config_path,
        env: &env,
        requirements: &requirements,
        command,
        source: None,
        library: None,
        clipboard: None,
        runner: None,
        copy_once_dir: None,
        clock: None,
    })
}

/// Boots from Rune's non-tooling arguments, for `AppSpec::new`.
pub fn boot_from_args() -> AppState {
    boot(cli::parse(rune::extra_args().iter().cloned()))
}

fn api_key_modal() -> Modal {
    Modal::new(
        "Klipy API key",
        "gif-search searches Klipy, which needs a free API key. Create one at the link below, then paste it here.",
    )
    .with_link("Get a free API key", API_KEY_URL)
    .with_input()
    .with_primary("Save")
}

fn error_modal(title: &str, message: impl Into<String>) -> Modal {
    Modal::new(title, message).with_primary("Quit")
}

fn proceed(state: &mut AppState, command: Command) {
    match command {
        Command::Version => {}
        Command::Home => {
            state.mode = Mode::Home;
        }
        Command::Search(query) => {
            state.query = TextEdit::new(query);
            state.mode = Mode::Search;
            state.search_first_page();
        }
    }
}

impl AppState {
    /// The items currently shown: the whole list in search mode, the title-filtered library
    /// at home. Case-insensitive.
    pub fn visible_items(&self) -> Vec<&GifResult> {
        if self.mode != Mode::Home || self.query.text.trim().is_empty() {
            return self.items.iter().collect();
        }
        let needle = self.query.text.trim().to_lowercase();
        self.items
            .iter()
            .filter(|item| item.title.to_lowercase().contains(&needle))
            .collect()
    }

    /// Starts a brand-new search at page 1; results replace the grid when they land.
    /// Queues a copy of the selected item; `poll` runs it a frame later.
    pub fn request_copy(&mut self, once: bool, image: bool) {
        let Some(item) = self.visible_items().get(self.selected).cloned() else {
            return;
        };
        self.copy_request = Some(CopyRequest {
            item: item.clone(),
            once,
            image,
        });
        self.status = Some(
            if image {
                STATUS_CREATING_IMAGE
            } else {
                STATUS_COPYING_GIF
            }
            .to_string(),
        );
        self.status_until = f64::INFINITY;
        self.copy_cooldown = 1;
    }

    pub fn start_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }

        self.mode = Mode::Search;
        self.search_query = query.to_string();
        self.generation += 1;
        self.items.clear();
        self.selected = 0;
        self.page = 0;
        self.has_next = false;
        self.status = Some(format!("Searching “{query}”…"));
        self.status_until = f64::INFINITY;
        self.request = Some(Request {
            query: query.to_string(),
            page: 1,
            generation: self.generation,
        });
        self.request_cooldown = 1;
    }

    /// Queues the next page when the bottom row becomes visible.
    pub fn request_next_page(&mut self) {
        if !self.has_next
            || self.request.is_some()
            || self.search_query.is_empty()
            || self.items.is_empty()
        {
            return;
        }

        self.request = Some(Request {
            query: self.search_query.clone(),
            page: self.page + 1,
            generation: self.generation,
        });
        self.request_cooldown = 1;
        self.status = Some("Loading more gifs…".to_string());
        self.status_until = f64::INFINITY;
    }

    fn search_first_page(&mut self) {
        self.start_search(&self.query.text.clone());
        let Some(request) = self.request.take() else {
            return;
        };
        let result = self
            .source
            .search(&request.query, request.page, self.config.per_page);
        let mut tx = Tx::default();
        apply_page(self, request.generation, request.page, result, 0.0, &mut tx);
    }
}

enum CopyOutcome {
    Library,
    Once,
}

fn execute_copy(state: &mut AppState, request: CopyRequest, now: f64, tx: &mut Tx) -> bool {
    let image = request.image;
    let outcome = if image {
        copy_image(state, &request)
    } else {
        copy_gif(state, &request)
    };

    match outcome {
        Ok(outcome) => {
            state.status = Some(
                match (image, outcome) {
                    (false, CopyOutcome::Library) => STATUS_GIF_COPIED,
                    (false, CopyOutcome::Once) => STATUS_GIF_COPIED_ONCE,
                    (true, CopyOutcome::Library) => STATUS_IMAGE_COPIED,
                    (true, CopyOutcome::Once) => STATUS_IMAGE_COPIED_ONCE,
                }
                .to_string(),
            );
            state.status_until = now + 5.0;
            state.quit_requested = true;
            tx.quit();
        }
        Err(message) => {
            state.status = Some(if image {
                format!("{STATUS_IMAGE_FAILED}: {message}")
            } else {
                message
            });
            state.status_until = now + 5.0;
        }
    }
    true
}

fn copy_image(state: &mut AppState, request: &CopyRequest) -> Result<CopyOutcome, String> {
    let item = &request.item;
    let cached = item
        .file
        .clone()
        .filter(|_| item.kind == Some(Kind::Webp))
        .or_else(|| {
            state.library.as_ref().and_then(|library| {
                library
                    .find(&item.id, Kind::Webp)
                    .map(|entry| library.path_for(entry))
            })
        });
    if let Some(path) = cached {
        if let Some(library) = state.library.as_mut() {
            let _ = library.bump(&item.id, Kind::Webp);
        }
        state
            .clipboard
            .copy_file(&path)
            .map_err(|error| error.to_string())?;
        return Ok(CopyOutcome::Library);
    }

    if request.once {
        fs::create_dir_all(&state.copy_once_dir).map_err(|error| {
            format!(
                "Could not create {}: {error}",
                state.copy_once_dir.display()
            )
        })?;
        let bytes = library::fetch_image_bytes(
            state.source.as_ref(),
            state.runner.as_ref(),
            item,
            &state.copy_once_dir,
        )
        .map_err(|error| error.to_string())?;
        let path = state
            .copy_once_dir
            .join(format!("{}.webp", library::safe_stem(&item.id)));
        library::write_atomic(&path, &bytes).map_err(|error| error.to_string())?;
        if let Err(error) = state.clipboard.copy_file(&path) {
            let _ = fs::remove_file(&path);
            return Err(error.to_string());
        }
        return Ok(CopyOutcome::Once);
    }

    let added_at = (state.clock)();
    let library = state
        .library
        .as_mut()
        .ok_or_else(|| "Library unavailable".to_string())?;
    let entry = library::save_webp(
        library,
        state.source.as_ref(),
        item,
        state.runner.as_ref(),
        added_at,
    )
    .map_err(|error| error.to_string())?;
    let path = library.path_for(&entry);
    state
        .clipboard
        .copy_file(&path)
        .map_err(|error| error.to_string())?;
    Ok(CopyOutcome::Library)
}

fn copy_gif(state: &mut AppState, request: &CopyRequest) -> Result<CopyOutcome, String> {
    let item = &request.item;
    let kind = item.kind.unwrap_or(Kind::Gif);

    // An item already in the library (including a search result whose id is cached) copies
    // instantly and moves to the front, no matter which binding was used.
    let cached = item.file.clone().or_else(|| {
        state.library.as_ref().and_then(|library| {
            library
                .find(&item.id, kind)
                .map(|entry| library.path_for(entry))
        })
    });
    if let Some(path) = cached {
        if let Some(library) = state.library.as_mut() {
            let _ = library.bump(&item.id, kind);
        }
        state
            .clipboard
            .copy_file(&path)
            .map_err(|error| error.to_string())?;
        return Ok(CopyOutcome::Library);
    }

    if request.once {
        fs::create_dir_all(&state.copy_once_dir).map_err(|error| {
            format!(
                "Could not create {}: {error}",
                state.copy_once_dir.display()
            )
        })?;
        let bytes = library::fetch_gif_bytes(
            state.source.as_ref(),
            state.runner.as_ref(),
            item,
            &state.copy_once_dir,
        )
        .map_err(|error| error.to_string())?;
        let path = state.copy_once_dir.join(format!(
            "{}.{}",
            library::safe_stem(&item.id),
            kind.extension()
        ));
        library::write_atomic(&path, &bytes).map_err(|error| error.to_string())?;
        if let Err(error) = state.clipboard.copy_file(&path) {
            let _ = fs::remove_file(&path);
            return Err(error.to_string());
        }
        return Ok(CopyOutcome::Once);
    }

    let added_at = (state.clock)();
    let library = state
        .library
        .as_mut()
        .ok_or_else(|| "Library unavailable".to_string())?;
    let entry = library::save_gif(
        library,
        state.source.as_ref(),
        item,
        state.runner.as_ref(),
        added_at,
    )
    .map_err(|error| error.to_string())?;
    let path = library.path_for(&entry);
    state
        .clipboard
        .copy_file(&path)
        .map_err(|error| error.to_string())?;
    Ok(CopyOutcome::Library)
}

/// Applies one request's result, ignoring responses from an older generation. Returns whether
/// the state changed.
pub fn apply_page(
    state: &mut AppState,
    generation: u64,
    page_number: u32,
    result: Result<crate::klipy::Page, crate::klipy::KlipyError>,
    now: f64,
    tx: &mut Tx,
) -> bool {
    if generation != state.generation {
        return false;
    }

    match result {
        Ok(mut page) => {
            // Rune's native image cache cannot fetch URLs, so bring the `sm` thumbnails down
            // with the same source before the grid asks for bytes.
            for item in &mut page.items {
                if item.thumb_bytes.is_none() && !item.thumb.url.is_empty() {
                    item.thumb_bytes = state
                        .source
                        .download(&item.thumb.url)
                        .ok()
                        .map(|bytes| bytes.into());
                }
            }
            state.page = page_number;
            state.has_next = page.has_next;
            let page_was_empty = page.items.is_empty();
            if page_number <= 1 {
                state.items = page.items;
                state.selected = 0;
            } else {
                state.items.extend(page.items);
            }

            if page_number <= 1 && state.items.is_empty() {
                state.status = Some("No results.".to_string());
                state.status_until = now + 5.0;
            } else if page_number > 1 && page_was_empty {
                state.has_next = false;
                state.status = None;
            } else {
                state.status = None;
            }

            if page_number <= 1 {
                if let Some(item) = state.items.first() {
                    tx.focus(grid::cell_key(item), false);
                } else {
                    tx.focus("grid", false);
                }
            }
            true
        }
        Err(error) => {
            state.status = Some(format!("Search failed: {error}"));
            state.status_until = now + 5.0;
            if page_number <= 1 {
                tx.focus("search", false);
            }
            true
        }
    }
}

/// Movement keys, checked against the configured bindings. Root `on_key` is skipped while a
/// text field has focus, so typing never moves the selection.
pub fn on_key(state: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if matches!(state.mode, Mode::ApiKeyModal | Mode::ErrorModal) {
        return false;
    }

    if matches!(event.key, rune::Key::Escape) {
        state.quit_requested = true;
        tx.quit();
        return true;
    }

    let keybinds = &state.config.keybinds;
    let bound = |action: Action| {
        keybinds
            .get(action)
            .iter()
            .any(|combo| combo.matches(event))
    };

    if bound(Action::FocusSearch) {
        tx.focus("search", true);
        return true;
    }

    if bound(Action::Copy) {
        state.request_copy(false, false);
        return true;
    }
    if bound(Action::CopyOnce) {
        state.request_copy(true, false);
        return true;
    }
    if bound(Action::CopyImage) {
        state.request_copy(false, true);
        return true;
    }
    if bound(Action::CopyImageOnce) {
        state.request_copy(true, true);
        return true;
    }

    let count = state.visible_items().len();
    let columns = grid::columns(state.grid_width);

    let next = if bound(Action::MoveLeft) {
        Some(state.selected.saturating_sub(1))
    } else if bound(Action::MoveRight) {
        Some((state.selected + 1).min(count.saturating_sub(1)))
    } else if bound(Action::MoveUp) {
        Some(state.selected.saturating_sub(columns))
    } else if bound(Action::MoveDown) {
        Some((state.selected + columns).min(count.saturating_sub(1)))
    } else {
        None
    };

    match next {
        Some(index) => {
            state.selected = index;
            if let Some(item) = state.visible_items().get(index) {
                tx.scroll_into_view(grid::cell_key(item));
            }
            true
        }
        None => false,
    }
}

/// Per-frame state upkeep: status timeout and selection clamping after a filter changes.
pub fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    if state.mode == Mode::Search && state.query.text.is_empty() {
        state.mode = Mode::Home;
        state.items.clear();
        state.has_next = false;
        state.selected = 0;
        state.status = None;
        state.request = None;
        state.search_query.clear();
        state.page = 0;
        refresh_home(state);
        changed = true;
    }

    if state.status.is_some() && now >= state.status_until {
        state.status = None;
        changed = true;
    }

    let count = state.visible_items().len();
    if state.selected >= count {
        state.selected = count.saturating_sub(1);
        changed = true;
    }

    if state.request_cooldown > 0 {
        state.request_cooldown -= 1;
    } else if let Some(request) = state.request.take() {
        let result = state
            .source
            .search(&request.query, request.page, state.config.per_page);
        changed |= apply_page(state, request.generation, request.page, result, now, tx);
    }

    if state.copy_cooldown > 0 {
        state.copy_cooldown -= 1;
    } else if let Some(request) = state.copy_request.take() {
        changed |= execute_copy(state, request, now, tx);
    }

    if state.initial_focus && matches!(state.mode, Mode::Home | Mode::Search) {
        // Home and a page with results focus the grid, so movement and Enter act on the
        // selection immediately. An empty search page keeps the search box for a retry.
        match state.items.first() {
            Some(item) => tx.focus(grid::cell_key(item), false),
            None if state.mode == Mode::Search => tx.focus("search", false),
            None => tx.focus("grid", false),
        }
        state.initial_focus = false;
        changed = true;
    }

    changed
}

fn modal_edit(state: &mut AppState) -> &mut TextEdit {
    &mut state
        .modal
        .as_mut()
        .expect("input modal present")
        .input
        .as_mut()
        .expect("modal has an input")
        .edit
}

fn on_modal_action(state: &mut AppState, action: ModalAction, tx: &mut Tx) {
    match state.mode {
        Mode::ApiKeyModal => match action {
            ModalAction::Submit(value) => save_api_key(state, &value),
            ModalAction::Link(url) => {
                let _ = tx.open_url(&url);
            }
            _ => {}
        },
        Mode::ErrorModal => {
            if matches!(action, ModalAction::Primary | ModalAction::Secondary) {
                tx.quit();
            }
        }
        _ => {}
    }
}

fn save_api_key(state: &mut AppState, raw: &str) {
    let key = raw.trim();
    if key.is_empty() {
        return;
    }
    if let Err(error) = config::set_api_key(&state.config_path, key) {
        state.mode = Mode::ErrorModal;
        state.modal = Some(error_modal("Cannot save API key", error.to_string()));
        return;
    }
    state.config.api_key = Some(key.to_string());
    state.modal = None;
    let command = state.pending.take().unwrap_or(Command::Home);
    proceed(state, command);
}

fn modal_handlers() -> modal::Handlers<AppState> {
    modal::Handlers {
        edit: Some(modal_edit),
        action: Rc::new(on_modal_action),
    }
}

pub fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let colors = state.config.colors;
    match state.mode {
        Mode::Home | Mode::Search => home_shell(state, colors, cx.env().scale),
        Mode::ApiKeyModal | Mode::ErrorModal => {
            let modal_layer = match &state.modal {
                Some(modal) => modal::view(modal, colors, modal_handlers()),
                None => el().key("modal-missing"),
            };
            col()
                .key("root")
                .w_full()
                .h_full()
                .fill(colors.background)
                .child(modal_layer)
        }
    }
}

fn home_shell(state: &AppState, colors: crate::theme::Palette, scale: f32) -> El {
    let search = text_input(&state.query, type_::BODY)
        .key("search")
        .label("Search")
        .placeholder("Search GIFs", colors.muted)
        .single_line()
        .color(colors.text)
        .w_full()
        .h(44.0)
        .padding(12.0)
        .radius(8.0)
        .fill(colors.surface)
        .on_edit(|state: &mut AppState| &mut state.query)
        .on_input_key(
            |state: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx| {
                if !matches!(event.key, rune::Key::Escape) {
                    return false;
                }
                state.query = TextEdit::new("");
                state.mode = Mode::Home;
                state.has_next = false;
                state.selected = 0;
                state.status = None;
                state.request = None;
                state.search_query.clear();
                state.page = 0;
                refresh_home(state);
                match state.items.first() {
                    Some(item) => tx.focus(grid::cell_key(item), false),
                    None => tx.focus("grid", false),
                }
                true
            },
        )
        .on_submit(|state: &mut AppState, _tx: &mut Tx| {
            let query = state.query.text.clone();
            state.start_search(&query);
        });

    let items = state.visible_items();
    let empty = if state.mode == Mode::Search {
        "No results."
    } else {
        "Your library is empty"
    };

    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(colors.background)
        .on_key(on_key)
        .child(col().w_full().padding(16.0).child(search))
        .child(grid::view(
            &items,
            state.selected,
            colors,
            empty,
            state.images.as_ref(),
            scale,
        ))
        .child(footer::view(
            colors,
            &state.config.keybinds,
            state.status.as_deref(),
        ))
}
