//! App state, startup order and the root view.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use rune::tok::type_;
use rune::{Cx, El, TextEdit, Tx, col, el, row, text, text_input};

use crate::cli::{self, Command};
use crate::clipboard::{Clipboard, EmptyClipboard, SystemClipboard};
use crate::command::{CommandRunner, SystemRunner};
use crate::config::{self, Config};
use crate::keybinds::{Action, Combo, ComboKey, SETTINGS_SHORTCUT, SHORTCUTS_SHORTCUT};
use crate::klipy::{EmptySource, GifResult, GifSource, HttpSource, KlipyError, Media, Page};
use crate::library::{self, Entry, Kind, Library, paths};
use crate::requirements;
use crate::ui::media::Media as MediaPath;
use crate::ui::modal::{self, Modal, ModalAction};
use crate::ui::{footer, grid, import, settings};

const API_KEY_URL: &str = "https://partner.klipy.com/api-keys";

/// The window size the app opens with; tests use the same source.
pub const WINDOW_SIZE: (f32, f32) = (1056.0, 720.0);

pub const STATUS_COPYING_GIF: &str = "Copying GIF…";
pub const STATUS_GIF_COPIED: &str = "GIF copied";
pub const STATUS_GIF_COPIED_ONCE: &str = "GIF copied · not saved";
pub const STATUS_CREATING_IMAGE: &str = "Creating image…";
pub const STATUS_IMAGE_COPIED: &str = "Image copied";
pub const STATUS_IMAGE_COPIED_ONCE: &str = "Image copied · not saved";
pub const STATUS_IMAGE_FAILED: &str = "Could not create image";
pub const STATUS_IMPORTING: &str = "Importing";
/// How long a library item stays armed before the delete presses must start again.
pub const DELETE_ARM_SECONDS: f64 = 2.0;
/// How long a refused delete or rename stays in the footer.
pub const REFUSED_SECONDS: f64 = 1.5;
/// The second half of the armed footer hint; the binding renders in front of it.
pub const STATUS_DELETE_ARMED: &str = "again to delete · any other key cancels";
pub const STATUS_DELETE_CACHED_ONLY: &str = "Can only delete cached items";
pub const STATUS_DELETE_FAILED: &str = "Could not delete";
pub const STATUS_RENAME_LIBRARY_ONLY: &str = "Can only rename library items";
pub const STATUS_IMPORTED: &str = "Imported";
pub const STATUS_SKIPPED: &str = "skipped";

/// The footer while the startup scan's new files are still being adopted.
pub fn optimising_status(left: usize) -> String {
    format!("Optimising {left} new files…")
}

/// Which screen or blocking state the app is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Home,
    Search,
    Import,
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

/// A queued network operation and the channel its worker uses to return the result.
pub struct NetworkJob<K, T> {
    key: K,
    result: mpsc::Receiver<Result<T, KlipyError>>,
}

/// Owns a worker's result sender and the UI waker, disconnecting before waking:
/// without a wake an idle app runs no frame, so `poll` would never drain a dead
/// worker's slot and `search_job` would block every later search. Dropping the
/// sender first guarantees a woken frame observes the disconnect (or the queued
/// result), and building the guard before `spawn` wakes even when spawning fails.
struct WorkerSignal<M> {
    sender: Option<mpsc::Sender<M>>,
    waker: Option<rune::Waker>,
}

impl<M> Drop for WorkerSignal<M> {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(wake) = self.waker.take() {
            wake();
        }
    }
}

impl<K, T: Send + 'static> NetworkJob<K, T> {
    fn start(
        key: K,
        waker: rune::Waker,
        work: impl FnOnce() -> Result<T, KlipyError> + Send + 'static,
    ) -> Self {
        let (sender, result) = mpsc::channel();
        let signal = WorkerSignal {
            sender: Some(sender),
            waker: Some(waker),
        };
        let _ = std::thread::Builder::new().spawn(move || {
            let mut signal = signal;
            let outcome = work();
            let _ = signal.sender.take().map(|sender| sender.send(outcome));
        });
        Self { key, result }
    }

    fn take(slot: &mut Option<Self>) -> Option<(K, Result<T, KlipyError>)> {
        let result = match slot.as_ref()?.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(KlipyError::message("network worker stopped"))
            }
        };
        Some((slot.take().unwrap().key, result))
    }
}

/// A pending delete: the variant under the selection and when the arm expires.
#[derive(Clone, Debug, PartialEq)]
pub struct DeleteArm {
    pub id: String,
    pub kind: Kind,
    pub until: f64,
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
    /// The selected cell of the grid on screen; on the import screen, the queue's selection
    /// (the results selection waits in `import_return_selected`).
    pub selected: usize,
    pub status: Option<String>,
    /// Wall-clock time (seconds) at which the status message reverts to hints.
    pub status_until: f64,
    /// Measured grid content width, updated by a layout watcher.
    pub grid_width: f32,
    pub generation: u64,
    pub source: Rc<dyn GifSource>,
    /// Whether `source` was injected by a test; saving a key must not replace it.
    pub source_injected: bool,
    /// Whether `source` can perform searches (an injected source or a configured HTTP source).
    pub source_ready: bool,
    pub modal: Option<Modal>,
    pub settings: Option<settings::Draft>,
    pub shortcuts_return_to_search: Option<bool>,
    /// The command to run once a blocking modal is resolved.
    pub pending: Option<Command>,
    /// The query whose results are currently shown (pagination uses it).
    pub search_query: String,
    /// The last page loaded for `search_query`.
    pub page: u32,
    /// The latest page request waiting for the search worker.
    pub request: Option<Request>,
    pub search_job: Option<NetworkJob<Request, Page>>,
    pub thumbnail_job: Option<NetworkJob<String, Vec<u8>>>,
    /// Frames to wait before running `request`, so the loading status paints first.
    pub request_cooldown: u8,
    /// The filtered library hits shown first for the current search (manifest order);
    /// remote Klipy results append after them.
    pub search_library: Vec<GifResult>,
    /// The query text a debounced search is waiting on, if any.
    pub debounce_target: Option<String>,
    /// Wall-clock time (seconds) of the last edit that (re)started the debounce wait.
    pub debounce_since: f64,
    /// Whether the initial search-box focus still has to be applied.
    pub initial_focus: bool,
    /// `quit` on the home grid asked the window to close.
    pub quit_requested: bool,
    /// The variant armed by a first `delete` press, if any.
    pub delete_armed: Option<DeleteArm>,
    /// The variant the open rename modal renames.
    pub renaming: Option<(String, Kind)>,
    /// The single media path (decodes visible items, lazily fetches thumbnails); set by
    /// [`setup`] (also usable from headless tests).
    pub media: Option<MediaPath>,
    /// The grid viewport's measured height, updated by a layout watcher.
    pub grid_viewport_h: f32,
    /// The grid viewport's top edge in window points, so the content's position gives the
    /// current scroll offset.
    pub grid_top: f32,
    /// How far the grid is scrolled vertically, in points.
    pub scroll_y: f32,
    /// Files queued on the import screen, as grid cells (name and size read from the file).
    pub import_items: Vec<GifResult>,
    /// The "Compress GIFs" checkbox; checked by default.
    pub import_compress: bool,
    /// `(done, total)` while an import runs, for the progress bar.
    pub import_progress: Option<(u32, u32)>,
    /// Files the last import could not decode or convert.
    pub import_skipped: u32,
    /// Dropped files with an unsupported extension: never queued, counted in the skipped total.
    pub import_rejected: Vec<PathBuf>,
    /// A batch is running; `quit` does nothing until it finishes.
    pub import_running: bool,
    /// The screen `quit` returns to (`Home` or `Search`), and its selection.
    pub import_return: Mode,
    pub import_return_selected: usize,
    /// The opened library backing the home screen.
    pub library: Option<Library>,
    pub clipboard: Rc<dyn Clipboard>,
    /// `Send + Sync` because the startup optimisation runs it on a background thread.
    pub runner: Arc<dyn CommandRunner + Send + Sync>,
    /// `<tmp>/gif-search` by default; copy-once must survive the app process.
    pub copy_once_dir: PathBuf,
    /// Wall-clock milliseconds for manifest timestamps; tests inject a fixed clock.
    pub clock: Rc<dyn Fn() -> u64>,
    pub copy_request: Option<CopyRequest>,
    pub copy_cooldown: u8,
    /// Files the startup scan found that are not adopted yet, oldest first; the footer counts them.
    pub optimise_queue: VecDeque<PathBuf>,
    /// The background pipeline run for the queue's first file, while it runs.
    pub optimise_job: Option<mpsc::Receiver<Result<library::Prepared, library::SaveError>>>,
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
            grid_width: WINDOW_SIZE.0,
            generation: 0,
            source: Rc::new(EmptySource),
            source_injected: false,
            source_ready: false,
            modal: None,
            settings: None,
            shortcuts_return_to_search: None,
            pending: None,
            search_query: String::new(),
            page: 0,
            request: None,
            search_job: None,
            thumbnail_job: None,
            request_cooldown: 0,
            search_library: Vec::new(),
            debounce_target: None,
            debounce_since: 0.0,
            initial_focus: true,
            quit_requested: false,
            delete_armed: None,
            renaming: None,
            media: None,
            grid_viewport_h: 0.0,
            grid_top: 0.0,
            scroll_y: 0.0,
            import_items: Vec::new(),
            import_compress: true,
            import_progress: None,
            import_skipped: 0,
            import_rejected: Vec::new(),
            import_running: false,
            import_return: Mode::Home,
            import_return_selected: 0,
            library: None,
            clipboard: Rc::new(EmptyClipboard),
            runner: Arc::new(SystemRunner),
            copy_once_dir: std::env::temp_dir().join("gif-search"),
            clock: Rc::new(now_millis),
            copy_request: None,
            copy_cooldown: 0,
            optimise_queue: VecDeque::new(),
            optimise_job: None,
        }
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// `AppSpec::setup`: create the media path with Rune's waker. Tests call it directly with a
/// no-op waker before building a `Runtime`.
pub fn setup(state: &mut AppState, waker: rune::Waker) {
    if state.media.is_none() {
        state.media = Some(MediaPath::new(waker));
    }
}

/// Everything startup needs, injected so tests never touch the real system.
pub struct StartOptions<'a> {
    pub config_path: &'a Path,
    pub display_height: Option<f64>,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub requirements: &'a requirements::Env,
    pub command: Command,
    /// `None` builds the real HTTP client once the config (and key) is loaded.
    pub source: Option<Rc<dyn GifSource>>,
    /// `None` resolves the configured/default directory; tests pass an opened temp library.
    pub library: Option<Library>,
    pub clipboard: Option<Rc<dyn Clipboard>>,
    pub runner: Option<Arc<dyn CommandRunner + Send + Sync>>,
    pub copy_once_dir: Option<PathBuf>,
    pub clock: Option<Rc<dyn Fn() -> u64>>,
}

/// Runs the startup order exactly: config load/seed → requirements → library → API key →
/// home/search.
pub fn start(options: StartOptions<'_>) -> AppState {
    let injected_source = options.source.is_some();
    let runner = options
        .runner
        .unwrap_or_else(|| Arc::new(SystemRunner) as Arc<dyn CommandRunner + Send + Sync>);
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
        source_injected: injected_source,
        source_ready: injected_source,
        ..AppState::default()
    };

    match Config::load_for_display(options.config_path, options.env, options.display_height) {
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

    match library.scan() {
        Ok(found) => state.optimise_queue = found.into(),
        Err(error) => {
            state.mode = Mode::ErrorModal;
            state.modal = Some(error_modal("Library error", error.to_string()));
            return state;
        }
    }

    state.items = home_items(&library);
    state.library = Some(library);
    advance_optimise(&mut state);

    if state.config.api_key.is_none() {
        state.mode = Mode::ApiKeyModal;
        state.pending = Some(options.command);
        state.modal = Some(api_key_modal());
        return state;
    }

    if !injected_source && let Some(key) = state.config.api_key.clone() {
        state.source = Rc::new(HttpSource::new(key));
    }
    state.source_ready = true;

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

/// The library entries matching `needle` (case-insensitive), most-recent-first.
fn library_filter(library: Option<&Library>, needle: &str) -> Vec<GifResult> {
    let Some(library) = library else {
        return Vec::new();
    };
    let needle = needle.to_lowercase();
    library
        .entries()
        .iter()
        .filter(|entry| entry.title.to_lowercase().contains(&needle))
        .map(|entry| entry_result(library, entry))
        .collect()
}

fn entry_result(library: &Library, entry: &Entry) -> GifResult {
    let path = library.path_for(entry);
    let url = library.url(entry);
    let media = Media {
        url,
        width: entry.width,
        height: entry.height,
        size: std::fs::metadata(&path).ok().map(|meta| meta.len()),
    };
    GifResult {
        id: entry.id.clone(),
        title: entry.title.clone(),
        thumb: media.clone(),
        copy: media,
        file: Some(path),
        kind: Some(entry.kind),
        compression_failed: entry.compression_failed,
    }
}

/// A dropped file as an import grid cell: named by its file name, sized from the file. The path is
/// the id, so two files of one name from different folders keep distinct cells.
fn import_item(path: &Path) -> GifResult {
    let media = Media {
        size: fs::metadata(path).ok().map(|meta| meta.len()),
        ..Media::default()
    };
    GifResult {
        id: path.display().to_string(),
        title: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
        thumb: media.clone(),
        copy: media,
        file: Some(path.to_path_buf()),
        kind: None,
        compression_failed: false,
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
    let displays = rune::displays();
    let display_height = displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
        .map(|display| f64::from(display.size.1) / display.scale);

    start(StartOptions {
        config_path: &config_path,
        display_height,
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
    /// The items currently shown: the whole list in search mode, the import queue on the import
    /// screen, the title-filtered library at home. Case-insensitive.
    pub fn visible_items(&self) -> Vec<&GifResult> {
        if self.mode == Mode::Import {
            return self.import_items.iter().collect();
        }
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

    /// Opens the import screen, remembering the view `quit` returns to. A second call while
    /// already importing keeps the selected files.
    pub fn open_import(&mut self) {
        if self.mode == Mode::Import {
            return;
        }
        self.import_return = self.mode;
        self.import_return_selected = self.selected;
        self.selected = 0;
        self.mode = Mode::Import;
        self.import_items.clear();
        self.import_compress = true;
        self.import_progress = None;
        self.import_skipped = 0;
        self.import_rejected.clear();
        self.import_running = false;
        self.status = None;
    }

    /// Adds supported files to the import queue, keeping earlier picks and dropping duplicates.
    /// Unsupported files are remembered once, for the skipped count.
    pub fn add_import_files(&mut self, paths: &[PathBuf]) {
        if self.import_running {
            return;
        }
        for path in paths {
            if !import::is_supported(path) {
                if !self.import_rejected.contains(path) {
                    self.import_rejected.push(path.clone());
                }
            } else if !self
                .import_items
                .iter()
                .any(|item| item.file.as_ref() == Some(path))
            {
                self.import_items.push(import_item(path));
            }
        }
    }

    /// Files this import screen skips: unsupported drops plus the batch's failures.
    pub fn import_skipped_total(&self) -> u32 {
        self.import_skipped + self.import_rejected.len() as u32
    }

    /// Cancels the import screen and returns to the view it replaced.
    pub fn leave_import(&mut self) {
        if self.mode == Mode::Import {
            self.mode = self.import_return;
            self.selected = self.import_return_selected;
            self.status = None;
        }
    }

    /// Starts the queued batch: one file per `poll` tick, so the progress bar paints.
    pub fn start_import(&mut self) {
        if self.import_running || self.import_items.is_empty() {
            return;
        }
        let total = self.import_items.len() as u32;
        self.import_running = true;
        self.import_skipped = 0;
        self.import_progress = Some((0, total));
        self.status = Some(importing_status(0, total));
        self.status_until = f64::INFINITY;
    }

    pub fn start_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }

        self.mode = Mode::Search;
        self.search_query = query.to_string();
        self.generation += 1;
        // The grid shows filtered library hits first (manifest order) and Klipy results
        // append after them.
        self.search_library = library_filter(self.library.as_ref(), query);
        self.items = self.search_library.clone();
        self.selected = 0;
        self.scroll_y = 0.0;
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

    /// Queues the next page when the bottom row of search results becomes visible.
    pub fn request_next_page(&mut self) {
        if self.mode != Mode::Search
            || !self.has_next
            || self.request.is_some()
            || self.search_job.is_some()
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
        if self.source.background().is_some() {
            return;
        }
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
    let outcome = copy(state, &request);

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
            state.status = Some(message);
            state.status_until = now + 5.0;
        }
    }
    true
}

/// Copies the request's item: a GIF copy takes the variant the item is, an image copy the WebP
/// variant. A variant already in the library (including a search result whose id is cached)
/// copies instantly and moves to the front, no matter which binding was used; otherwise it is
/// fetched, then stored in the library or, for a copy-once, in the temp directory.
fn copy(state: &mut AppState, request: &CopyRequest) -> Result<CopyOutcome, String> {
    let item = &request.item;
    let kind = if request.image {
        Kind::Webp
    } else {
        item.kind.unwrap_or(Kind::Gif)
    };
    let cached = item
        .file
        .clone()
        .filter(|_| !request.image || item.kind == Some(Kind::Webp))
        .or_else(|| {
            let library = state.library.as_ref()?;
            library
                .find(&item.id, kind)
                .map(|entry| library.path_for(entry))
        });

    let (path, outcome) = if let Some(path) = cached {
        if let Some(library) = state.library.as_mut() {
            let _ = library.bump(&item.id, kind);
        }
        (path, CopyOutcome::Library)
    } else if request.once {
        let dir = &state.copy_once_dir;
        fs::create_dir_all(dir)
            .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
        let bytes = library::fetch(
            kind,
            state.source.as_ref(),
            state.runner.as_ref(),
            item,
            dir,
        )
        .map_err(|error| error.to_string())?
        .bytes;
        let path = dir.join(format!(
            "{}.{}",
            library::safe_stem(&item.id),
            kind.extension()
        ));
        library::write_atomic(&path, &bytes).map_err(|error| error.to_string())?;
        (path, CopyOutcome::Once)
    } else {
        let added_at = (state.clock)();
        let library = state
            .library
            .as_mut()
            .ok_or_else(|| "Library unavailable".to_string())?;
        let (source, runner) = (state.source.as_ref(), state.runner.as_ref());
        let entry = library::save(kind, library, source, item, runner, added_at)
            .map_err(|error| error.to_string())?;
        (library.path_for(&entry), CopyOutcome::Library)
    };

    if let Err(error) = state.clipboard.copy_file(&path) {
        if matches!(outcome, CopyOutcome::Once) {
            let _ = fs::remove_file(&path);
        }
        return Err(error.to_string());
    }
    Ok(outcome)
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

    let handoff_focus = page_number <= 1
        && state.query.text.trim() == state.search_query
        && state.settings.is_none()
        && state.modal.is_none()
        && state.shortcuts_return_to_search.is_none();

    match result {
        Ok(mut page) => {
            state.page = page_number;
            state.has_next = page.has_next;
            if page_number <= 1 {
                // Library hits stay first; Klipy results append after them.
                state.items = state.search_library.clone();
                state.selected = 0;
            }
            // An id Klipy repeats (within a page or across pages) would give two cells one key.
            let mut seen: HashSet<String> =
                state.items.iter().map(|item| item.id.clone()).collect();
            page.items.retain(|item| seen.insert(item.id.clone()));
            // A page of only repeats counts as the end, or pagination would wait on it forever.
            let page_was_empty = page.items.is_empty();
            state.items.extend(page.items);

            if page_number <= 1 && state.items.is_empty() && state.search_library.is_empty() {
                state.status = Some("No results.".to_string());
                state.status_until = now + 5.0;
            } else if page_number > 1 && page_was_empty {
                state.has_next = false;
                state.status = None;
            } else {
                state.status = None;
            }

            // Page 1 hands focus to the grid so h/j/k/l move right away. The search box
            // claims no focus, or its model would win over this request.
            if handoff_focus {
                state.query.focused = false;
                tx.scroll_to_instant(grid::viewport_key(state.mode), 0.0, 0.0);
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
            if handoff_focus {
                // The grid keeps the library hits; the query stays for editing.
                state.query.focused = false;
                focus_grid(state, tx);
            }
            true
        }
    }
}

/// The selected home item's manifest variant, when it is a cached library item. Search
/// results are never library variants, even the library hits a debounced search shows
/// first: deleting or renaming there would rebuild the grid from the library and destroy
/// the results, so search mode always refuses.
fn selected_library_variant(state: &AppState) -> Option<(String, Kind)> {
    if state.mode == Mode::Search {
        return None;
    }
    let items = state.visible_items();
    let item = items.get(state.selected)?;
    let kind = item.kind?;
    item.file.as_ref()?;
    state.library.as_ref()?.find(&item.id, kind)?;
    Some((item.id.clone(), kind))
}

/// First press arms the selected variant for [`DELETE_ARM_SECONDS`]; a second press removes
/// that one file and manifest entry. Search results are refused with the cached-only status.
fn handle_delete(state: &mut AppState, now: f64) -> bool {
    let Some((id, kind)) = selected_library_variant(state) else {
        state.delete_armed = None;
        return refuse(state, STATUS_DELETE_CACHED_ONLY, now);
    };

    let armed = state.delete_armed.clone();
    if let Some(armed) = armed
        && armed.id == id
        && armed.kind == kind
        && now < armed.until
    {
        if let Some(library) = state.library.as_mut()
            && let Err(error) = library.delete(&id, kind)
        {
            state.delete_armed = None;
            state.status = Some(format!("{STATUS_DELETE_FAILED}: {error}"));
            state.status_until = now + 5.0;
            return true;
        }
        state.delete_armed = None;
        refresh_home(state);
        let count = state.visible_items().len();
        state.selected = state.selected.min(count.saturating_sub(1));
        state.status = None;
        state.status_until = 0.0;
        return true;
    }

    let binding = state
        .config
        .keybinds
        .get(Action::Delete)
        .first()
        .map(|combo| combo.render())
        .unwrap_or_default();
    state.delete_armed = Some(DeleteArm {
        id,
        kind,
        until: now + DELETE_ARM_SECONDS,
    });
    state.status = Some(format!("{binding} {STATUS_DELETE_ARMED}"));
    state.status_until = now + DELETE_ARM_SECONDS;
    true
}

/// Shows why an action does not apply to the selection for [`REFUSED_SECONDS`].
fn refuse(state: &mut AppState, message: &str, now: f64) -> bool {
    state.status = Some(message.to_string());
    state.status_until = now + REFUSED_SECONDS;
    true
}

/// Opens the rename modal on the selected library variant, its name in the input and selected.
/// Search results are refused.
fn open_rename(state: &mut AppState, now: f64) -> bool {
    let Some((id, kind)) = selected_library_variant(state) else {
        return refuse(state, STATUS_RENAME_LIBRARY_ONLY, now);
    };
    let title = state.visible_items()[state.selected].title.clone();
    let mut edit = TextEdit::new(title.clone());
    edit.set_selection(0, title.len());
    let mut modal = Modal::new("Rename", "Enter a new name.")
        .with_primary("Save")
        .dismissable();
    modal.input = Some(modal::ModalInput { edit });
    state.modal = Some(modal);
    state.renaming = Some((id, kind));
    true
}

/// Renames the variant behind the open modal. A refusal or failure keeps the modal open with
/// the reason as its message; success refreshes home with the selection on the same index.
fn submit_rename(state: &mut AppState, name: &str, tx: &mut Tx) {
    let (Some((id, kind)), Some(library)) = (state.renaming.clone(), state.library.as_mut()) else {
        return;
    };
    match library.rename(&id, kind, name) {
        Ok(_) => {
            refresh_home(state);
            close_rename(state, tx);
        }
        Err(error) => {
            if let Some(modal) = state.modal.as_mut() {
                modal.message = error.to_string();
            }
        }
    }
}

fn close_rename(state: &mut AppState, tx: &mut Tx) {
    state.modal = None;
    state.renaming = None;
    focus_grid(state, tx);
}

fn importing_status(done: u32, total: u32) -> String {
    format!("{STATUS_IMPORTING} {done} / {total}…")
}

/// Processes the next queued file. One file per tick keeps the progress bar painting; failures
/// are counted and never stop the batch.
fn advance_import(state: &mut AppState, now: f64) -> bool {
    let Some((done, total)) = state.import_progress else {
        state.import_running = false;
        return true;
    };
    if done >= total {
        finish_import(state, now, total);
        return true;
    }

    let Some(path) = state.import_items[done as usize].file.clone() else {
        return false;
    };
    let added_at = (state.clock)();
    let compress = state.import_compress;
    let runner = state.runner.clone();
    let result = match state.library.as_mut() {
        Some(library) => library::import_file(library, runner.as_ref(), &path, compress, added_at),
        None => Err(library::SaveError::Unsupported),
    };
    if result.is_err() {
        state.import_skipped += 1;
    }

    let next = done + 1;
    state.import_progress = Some((next, total));
    state.status = Some(importing_status(next, total));
    state.status_until = f64::INFINITY;
    true
}

fn finish_import(state: &mut AppState, now: f64, total: u32) {
    let imported = total.saturating_sub(state.import_skipped);
    state.import_running = false;
    state.import_progress = None;
    state.import_items.clear();
    state.import_return = Mode::Home;
    // A page parked while the batch ran must not land on Home: invalidate the
    // search (bumping the generation) before the next poll can take it.
    return_home(state);
    let skipped = state.import_skipped_total();
    state.status = Some(if skipped > 0 {
        format!("{STATUS_IMPORTED} {imported} · {skipped} {STATUS_SKIPPED}")
    } else {
        format!("{STATUS_IMPORTED} {imported}")
    });
    state.status_until = now + 5.0;
}

/// Adopts the startup scan's new files in queue order (oldest first, so the newest ends at the
/// front). A file the pipeline must rewrite runs [`library::prepare_file`] on a background
/// thread that wakes the app when done; the files behind it wait, so the order holds. Only
/// `adopt`, here on the UI thread, touches the manifest. A file that fails is left untouched
/// and leaves the queue, so it is not retried before the next startup.
fn advance_optimise(state: &mut AppState) -> bool {
    let mut changed = false;
    while let Some(path) = state.optimise_queue.front().cloned() {
        let result = match &state.optimise_job {
            Some(job) => match job.try_recv() {
                Ok(result) => result.map(Some),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Err(library::SaveError::Unsupported),
            },
            None if library::needs_rewrite(&path) => {
                // `setup` provides the waker; until then (and in tests without it) the job waits.
                let (Some(library), Some(waker)) = (
                    state.library.as_ref(),
                    state.media.as_ref().map(MediaPath::waker),
                ) else {
                    break;
                };
                let (sender, receiver) = mpsc::channel();
                let dir = library.dir().to_path_buf();
                let runner = state.runner.clone();
                let signal = WorkerSignal {
                    sender: Some(sender),
                    waker: Some(waker),
                };
                std::thread::spawn(move || {
                    let mut signal = signal;
                    let outcome = library::prepare_file(&dir, runner.as_ref(), &path, true);
                    let _ = signal.sender.take().map(|sender| sender.send(outcome));
                });
                state.optimise_job = Some(receiver);
                break;
            }
            None => Ok(None),
        };
        state.optimise_job = None;
        state.optimise_queue.pop_front();
        changed = true;
        if let (Ok(prepared), Some(library)) = (result, state.library.as_mut()) {
            let _ = library.adopt(&path, prepared);
        }
    }

    // Search results stay on screen; going home refreshes them anyway.
    if changed && state.mode != Mode::Search {
        // `items` still holds the old list here, so this is the item the user had selected.
        let selected = state
            .visible_items()
            .get(state.selected)
            .map(|item| (item.id.clone(), item.kind));
        refresh_home(state);
        if state.mode == Mode::Home
            && let Some(index) = state
                .visible_items()
                .iter()
                .position(|item| Some((item.id.clone(), item.kind)) == selected)
        {
            state.selected = index;
        }
    }
    changed
}

/// The footer's status: a transient message first, then the startup optimisation's progress.
fn footer_status(state: &AppState) -> Option<String> {
    state.status.clone().or_else(|| {
        (!state.optimise_queue.is_empty()).then(|| optimising_status(state.optimise_queue.len()))
    })
}

/// Restores the home library and clears all search state. Used when the app leaves search mode,
/// whether the query was emptied or `quit` went back from the results.
fn return_home(state: &mut AppState) {
    state.mode = Mode::Home;
    state.query = TextEdit::new("");
    state.items.clear();
    state.has_next = false;
    state.selected = 0;
    state.scroll_y = 0.0;
    state.status = None;
    state.request = None;
    state.search_query.clear();
    state.generation += 1;
    state.page = 0;
    refresh_home(state);
}

/// Hands keyboard focus to the grid: the selected cell, or the viewport when the list is empty.
fn focus_grid(state: &AppState, tx: &mut Tx) {
    match state.visible_items().get(state.selected) {
        Some(item) => tx.focus(grid::cell_key(item), false),
        None => tx.focus(grid::viewport_key(state.mode), false),
    }
}

/// Grid keys, checked against the configured bindings. A focused text field keeps plain keys
/// and Enter, so typing never moves the selection; Ctrl chords it does not edit with reach here.
pub fn on_key(state: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    // The rename modal sits over home; its keys belong to it, never to the grid.
    if state.modal.is_some() || matches!(state.mode, Mode::ApiKeyModal | Mode::ErrorModal) {
        return false;
    }

    if state.settings.is_some() {
        return false;
    }

    // Native key events can report the shifted character or its base slash.
    let shifted_question = Combo {
        shift: true,
        ..SHORTCUTS_SHORTCUT
    };
    let shifted_slash = Combo {
        key: ComboKey::Text('/'),
        ..shifted_question
    };
    if SHORTCUTS_SHORTCUT.matches(event)
        || shifted_question.matches(event)
        || shifted_slash.matches(event)
    {
        if state.shortcuts_return_to_search.is_some() {
            close_shortcuts(state, tx);
        } else {
            open_shortcuts(state);
        }
        return true;
    }
    if state.shortcuts_return_to_search.is_some() {
        return false;
    }

    if SETTINGS_SHORTCUT.matches(event) {
        let mut size = TextEdit::new(state.config.grid_min_side.to_string());
        size.set_selection(0, size.text.len());
        state.settings = Some(settings::Draft {
            grid_min_side: size,
            library_path: TextEdit::new(state.config.library_path.as_deref().unwrap_or_default()),
            debounce_ms: TextEdit::new(state.config.debounce_ms.to_string()),
            focus_search_on_startup: state.config.focus_search_on_startup,
            return_to_search: state.query.focused,
            error: None,
        });
        if state.delete_armed.take().is_some() {
            state.status = None;
            state.status_until = 0.0;
        }
        return true;
    }
    // The import screen's grid holds the queue: `quit` cancels and returns to the previous
    // view, `delete` drops the selected file from the queue in one press (nothing on disk is
    // touched; `poll` clamps the selection), and movement moves the selection. Mid-batch,
    // `quit` and `delete` do nothing.
    if state.mode == Mode::Import {
        if bound(state, event, Action::Quit) {
            quit_or_back(state, tx);
            return true;
        }
        if bound(state, event, Action::Delete) {
            if !state.import_running && state.selected < state.import_items.len() {
                state.import_items.remove(state.selected);
            }
            return true;
        }
        return move_selection(state, event, tx);
    }

    // Any key but delete ends a pending delete before it does anything else.
    if state.delete_armed.is_some() && !bound(state, event, Action::Delete) {
        state.delete_armed = None;
        state.status = None;
        state.status_until = 0.0;
    }

    let bound = |action: Action| bound(state, event, action);

    // Chords a focused search field passes on must not act on the grid behind it.
    if state.query.focused
        && [Action::Delete, Action::Rename, Action::Import, Action::Quit]
            .into_iter()
            .any(bound)
    {
        return false;
    }

    if bound(Action::Quit) {
        quit_or_back(state, tx);
        return true;
    }

    if bound(Action::Delete) {
        return handle_delete(state, tx.clock());
    }

    if bound(Action::Rename) {
        return open_rename(state, tx.clock());
    }

    if bound(Action::Import) {
        state.open_import();
        focus_grid(state, tx);
        return true;
    }

    if bound(Action::FocusSearch) {
        state.query.set_selection(0, state.query.text.len());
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

    move_selection(state, event, tx)
}

/// The `quit` action: back from the import screen (unless a batch runs) or Klipy results to the
/// view they replaced; on home, quit.
fn quit_or_back(state: &mut AppState, tx: &mut Tx) {
    state.delete_armed = None;
    match state.mode {
        Mode::Import => {
            if !state.import_running {
                state.leave_import();
            }
        }
        Mode::Search => {
            return_home(state);
            focus_grid(state, tx);
        }
        _ => {
            state.quit_requested = true;
            tx.quit();
        }
    }
}

/// Whether `event` matches one of `action`'s configured combos.
fn bound(state: &AppState, event: &rune::KeyEvent, action: Action) -> bool {
    state
        .config
        .keybinds
        .get(action)
        .iter()
        .any(|combo| combo.matches(event))
}

/// The configured movement bindings on whichever grid is shown: the selection moves, clamped to
/// the list, and stays scrolled into view.
fn move_selection(state: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    let bound = |action: Action| bound(state, event, action);
    let count = state.visible_items().len();
    let columns = grid::columns(state.grid_width, state.config.grid_min_side);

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
        return_home(state);
        changed = true;
    }

    if state
        .delete_armed
        .as_ref()
        .is_some_and(|armed| now >= armed.until)
    {
        state.delete_armed = None;
        state.status = None;
        state.status_until = 0.0;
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

    // Typing pauses `debounce_ms` fire a search with library hits first and Klipy results
    // after them. No Enter needed; editing restarts the wait and emptying cancels it.
    // Arming needs the focused box, but the countdown survives defocus: Enter only moves
    // focus to the grid and the pending search still fires on its timer. An open overlay
    // (Settings, a modal, the shortcuts panel) pauses everything: nothing arms or fires
    // behind it, and the pending wait is cancelled.
    {
        let trimmed = state.query.text.trim().to_string();
        let overlay_open = state.settings.is_some()
            || state.modal.is_some()
            || state.shortcuts_return_to_search.is_some();
        let in_scope =
            !trimmed.is_empty() && matches!(state.mode, Mode::Home | Mode::Search) && !overlay_open;
        if state.query.focused && in_scope {
            if state.search_query != trimmed {
                if state.debounce_target.as_deref() != Some(trimmed.as_str()) {
                    state.debounce_target = Some(trimmed.clone());
                    state.debounce_since = now;
                }
            } else if state.debounce_target.is_some() {
                state.debounce_target = None;
            }
        } else if !in_scope {
            state.debounce_target = None;
        }
        if let Some(target) = state.debounce_target.clone()
            && in_scope
            && state.search_query != target
            && now - state.debounce_since >= f64::from(state.config.debounce_ms) / 1000.0
        {
            state.debounce_target = None;
            state.start_search(&target);
            changed = true;
        }
    }

    if matches!(state.mode, Mode::Home | Mode::Search)
        && let Some((request, result)) = NetworkJob::take(&mut state.search_job)
    {
        changed |= apply_page(state, request.generation, request.page, result, now, tx);
    }

    if state.mode == Mode::Search {
        if state.request_cooldown > 0 {
            state.request_cooldown -= 1;
        } else if state.search_job.is_none()
            && let Some(request) = state.request.take()
        {
            if let (Some(source), Some(media)) = (state.source.background(), state.media.as_ref()) {
                let query = request.query.clone();
                let page = request.page;
                let per_page = state.config.per_page;
                state.search_job = Some(NetworkJob::start(request, media.waker(), move || {
                    source.search(&query, page, per_page)
                }));
            } else {
                let result =
                    state
                        .source
                        .search(&request.query, request.page, state.config.per_page);
                changed |= apply_page(state, request.generation, request.page, result, now, tx);
            }
        }
    }

    if state.copy_cooldown > 0 {
        state.copy_cooldown -= 1;
    } else if let Some(request) = state.copy_request.take() {
        changed |= execute_copy(state, request, now, tx);
    }

    if state.import_running {
        changed |= advance_import(state, now);
    }

    changed |= advance_optimise(state);

    // Fetch one visible thumbnail at a time. Failure leaves the title fallback.
    // A landed result is applied before the next fetch starts: `pending` is only
    // cleared by `put_bytes`/`fail`, so starting first would requeue the same URL.
    if let Some(media) = state.media.as_ref() {
        if let Some((url, result)) = NetworkJob::take(&mut state.thumbnail_job) {
            match result {
                Ok(bytes) => media.put_bytes(&url, bytes),
                Err(_) => media.fail(&url),
            }
            changed = true;
        }
        if state.thumbnail_job.is_none()
            && let Some(url) = media.pending()
        {
            if let Some(source) = state.source.background() {
                let download_url = url.clone();
                state.thumbnail_job = Some(NetworkJob::start(url, media.waker(), move || {
                    source.download(&download_url)
                }));
            } else {
                let result = state.source.download(&url);
                match result {
                    Ok(bytes) => media.put_bytes(&url, bytes),
                    Err(_) => media.fail(&url),
                }
                changed = true;
            }
        }
    }
    if state
        .media
        .as_ref()
        .is_some_and(|media| media.take_landed())
    {
        changed = true;
    }
    if state
        .media
        .as_ref()
        .is_some_and(|media| media.take_decodes_landed())
    {
        changed = true;
    }

    if state.initial_focus && matches!(state.mode, Mode::Home | Mode::Search) {
        // Home and a page with results focus the grid, so movement and Enter act on the
        // selection immediately. An empty search page keeps the search box for a retry.
        // `focus_search_on_startup` keeps the launch focus in the box instead.
        //
        // A field whose model still says focused wins over a `tx.focus` request in the same
        // change, so launch clears that claim first; otherwise the search box keeps focus.
        if state.mode == Mode::Home && state.config.focus_search_on_startup {
            state.query.focused = true;
            tx.focus("search", false);
        } else {
            state.query.focused = false;
            match state.items.first() {
                Some(item) => tx.focus(grid::cell_key(item), false),
                None if state.mode == Mode::Search => tx.focus("search", false),
                None => tx.focus("grid", false),
            }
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
            if matches!(action, ModalAction::Primary) {
                tx.quit();
            }
        }
        _ if state.renaming.is_some() => match action {
            ModalAction::Submit(name) => submit_rename(state, &name, tx),
            ModalAction::Dismiss => close_rename(state, tx),
            _ => {}
        },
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
    if !state.source_injected {
        state.source = Rc::new(HttpSource::new(key.to_string()));
    }
    state.source_ready = true;
    let command = state.pending.take().unwrap_or(Command::Home);
    proceed(state, command);
}

fn modal_handlers() -> modal::Handlers<AppState> {
    modal::Handlers {
        edit: Some(modal_edit),
        action: Rc::new(on_modal_action),
    }
}

pub(crate) fn close_settings(state: &mut AppState, tx: &mut Tx) {
    if let Some(draft) = state.settings.take() {
        restore_overlay_focus(state, draft.return_to_search, tx);
    }
}

pub(crate) fn open_shortcuts(state: &mut AppState) {
    state.shortcuts_return_to_search = Some(state.query.focused);
    if state.delete_armed.take().is_some() {
        state.status = None;
        state.status_until = 0.0;
    }
}

pub(crate) fn close_shortcuts(state: &mut AppState, tx: &mut Tx) {
    if let Some(return_to_search) = state.shortcuts_return_to_search.take() {
        restore_overlay_focus(state, return_to_search, tx);
    }
}

fn restore_overlay_focus(state: &AppState, return_to_search: bool, tx: &mut Tx) {
    if return_to_search {
        tx.focus("search", false);
    } else {
        focus_grid(state, tx);
    }
}

pub(crate) fn save_settings(state: &mut AppState, tx: &mut Tx) {
    let Some(draft) = state.settings.as_mut() else {
        return;
    };
    let Ok(size @ 1..) = draft.grid_min_side.text.trim().parse::<u32>() else {
        draft.error = Some("Enter a positive whole number for thumbnail size.".to_owned());
        return;
    };
    let Ok(debounce @ 1..) = draft.debounce_ms.text.trim().parse::<u32>() else {
        draft.error = Some("Enter a positive whole number for the search debounce.".to_owned());
        return;
    };
    let focus_startup = draft.focus_search_on_startup;
    let input = draft.library_path.text.trim();
    let folder = (!input.is_empty()).then_some(input);
    let folder_changed = folder != state.config.library_path.as_deref();
    if folder_changed
        && let Some(path) = folder
        && let Err(error) = paths::resolve(Some(path), &|name| std::env::var(name).ok())
    {
        draft.error = Some(error.to_string());
        return;
    }
    if let Err(error) =
        config::set_preferences(&state.config_path, size, folder, debounce, focus_startup)
    {
        draft.error = Some(error.to_string());
        return;
    }

    state.config.grid_min_side = size;
    state.config.debounce_ms = debounce;
    state.config.focus_search_on_startup = focus_startup;
    state.config.library_path = folder.map(str::to_owned);
    close_settings(state, tx);
    if folder_changed {
        state.status = Some("Settings saved. Restart to switch library folders.".to_owned());
        state.status_until = tx.clock() + 5.0;
    }
}

pub fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let colors = state.config.colors;
    let scale = cx.env().scale;
    let screen = match state.mode {
        Mode::Home | Mode::Search => home_shell(state, colors, scale),
        Mode::Import => import_shell(state, colors, scale),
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
    };
    if let Some(draft) = &state.settings {
        screen.child(settings::view(draft, colors))
    } else if state.shortcuts_return_to_search.is_some() {
        screen.child(footer::shortcuts(&state.config.keybinds, colors))
    } else {
        screen
    }
}

fn import_shell(state: &AppState, colors: crate::theme::Palette, scale: f32) -> El {
    let title = text("Import files")
        .key("import-title")
        .font(type_::BODY)
        .color(colors.text)
        .grow(1.0)
        .h(HEADER_CONTENT_HEIGHT)
        .py(12.0);
    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(colors.background)
        .on_key(on_key)
        .child(header(colors, true, title))
        .child(import::view(state, colors))
        .child(grid::view(state, colors, "Dropped files show here", scale))
        .child(footer::view(
            colors,
            &state.config.keybinds,
            footer_status(state).as_deref(),
            footer::Screen::Import,
        ))
}

/// The height of the header's search box, or the title that takes its place.
const HEADER_CONTENT_HEIGHT: f32 = 44.0;

/// The header row every screen shows, `content` (the search box or a title) with the back button
/// to its left when `back`, and the 1 px divider spanning the window under it.
fn header(colors: crate::theme::Palette, back: bool, content: El) -> El {
    let mut row = row()
        .key("header")
        .w_full()
        .px(grid::INSET)
        .py(8.0)
        .gap(8.0)
        .center_y()
        // The header is the drag handle when caption controls are hidden.
        .window_drag();
    if back {
        row = row.child(back_button(colors));
    }
    col().w_full().child(row.child(content)).child(
        el().key("header-divider")
            .w_full()
            .h(1.0)
            .fill(colors.border),
    )
}

/// The header's back button: the `quit` action, which goes back on every screen that shows it.
pub fn back_button(colors: crate::theme::Palette) -> El {
    el().key("back")
        .role("button")
        .label("Back")
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        // The header content's height and top padding, so the arrow shares the title's and the
        // search text's line box (and baseline) instead of centring its glyph in its own box.
        .w(32.0)
        .h(HEADER_CONTENT_HEIGHT)
        .py(12.0)
        .justify_center()
        .radius(crate::theme::RADIUS)
        .child(text("←").font(type_::BODY).color(colors.text))
        .on_press_tx(quit_or_back)
}

fn home_shell(state: &AppState, colors: crate::theme::Palette, scale: f32) -> El {
    let shell = home_page(state, colors, scale);
    match &state.modal {
        Some(modal) => shell.child(modal::view(modal, colors, modal_handlers())),
        None => shell,
    }
}

fn home_page(state: &AppState, colors: crate::theme::Palette, scale: f32) -> El {
    let search = text_input(&state.query, type_::BODY)
        .key("search")
        .label("Search")
        .placeholder("Search GIFs", colors.muted)
        .single_line()
        .color(colors.text)
        .grow(1.0)
        .h(HEADER_CONTENT_HEIGHT)
        .py(12.0)
        .on_edit(|state: &mut AppState| &mut state.query)
        .on_input_key(
            |state: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx| {
                if !matches!(event.key, rune::Key::Escape) {
                    return false;
                }
                // Escape hands focus back to the grid and keeps whatever was typed: the library
                // filter stays applied, and a Klipy query stays in the box while its results show.
                state.query.focused = false;
                focus_grid(state, tx);
                true
            },
        )
        .on_submit(|state: &mut AppState, tx: &mut Tx| {
            // Enter never searches: it leaves the box for the grid, even with an empty
            // query. A pending debounce still fires on its timer.
            state.query.focused = false;
            focus_grid(state, tx);
        });

    let empty = if state.mode == Mode::Search {
        "No results."
    } else {
        "Your library is empty"
    };
    let footer_screen = if state.mode == Mode::Search {
        footer::Screen::Search
    } else {
        footer::Screen::Home
    };

    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(colors.background)
        .on_key(on_key)
        .child(header(colors, state.mode == Mode::Search, search))
        .child(grid::view(state, colors, empty, scale))
        .child(footer::view(
            colors,
            &state.config.keybinds,
            footer_status(state).as_deref(),
            footer_screen,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn worker_signal_disconnects_before_waking() {
        let (sender, receiver) = mpsc::channel::<Result<String, KlipyError>>();
        let receiver = Arc::new(std::sync::Mutex::new(receiver));
        let check = receiver.clone();
        let waker: rune::Waker = Arc::new(move || {
            let error = check.lock().unwrap().try_recv().unwrap_err();
            assert!(
                matches!(error, mpsc::TryRecvError::Disconnected),
                "the sender is gone before the wake"
            );
        });
        let signal = WorkerSignal {
            sender: Some(sender),
            waker: Some(waker),
        };
        drop(signal);
    }

    #[test]
    fn dropping_an_unspawned_signal_still_wakes() {
        let (sender, receiver) = mpsc::channel::<Result<String, KlipyError>>();
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let waker: rune::Waker = Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        {
            let _signal = WorkerSignal {
                sender: Some(sender),
                waker: Some(waker),
            };
        }
        assert_eq!(wakes.load(Ordering::SeqCst), 1, "the failed spawn wakes");
        assert!(
            matches!(
                receiver.try_recv().unwrap_err(),
                mpsc::TryRecvError::Disconnected
            ),
            "the slot drains on the next frame"
        );
    }
}
