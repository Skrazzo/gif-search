//! The one media path: decode and fetch only what the visible grid window shows.
//!
//! Every screen with media (home, search, import previews) goes through [`Media`]. Cells ask for
//! an image handle; a cell outside the window is never asked for, so Rune's cache never decodes
//! it, and a remote thumbnail is fetched lazily, at most one request at a time.
//!
//! This module is the only place allowed to call `ImageCache::file`, `ImageCache::load` or
//! `El::on_scroll_offset` (see `tests/single_media_path.rs`).

use std::borrow::Borrow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use rune::{Image, ImageCache, Waker};

use crate::klipy::GifResult;
use crate::ui::grid::{CELL_HEIGHT, GUTTER, IMAGE_POINT_SIZE};

/// Visible rows kept below the viewport, so a scroll of a few points into the next row does
/// not decode it a frame late.
pub const OVERSCAN_ROWS: usize = 1;

/// The most media byte arrays kept for reuse (remote thumbnails and library files); the oldest is
/// evicted first.
pub const BYTES_CACHE_ENTRIES: usize = 64;

/// The height of one grid row: a cell plus the gutter below it.
pub fn row_height() -> f32 {
    CELL_HEIGHT + GUTTER
}

/// The rows whose media must be ready: everything intersecting the viewport, plus
/// [`OVERSCAN_ROWS`] below. `scroll_y` is the viewport's vertical offset; `row_h` is one
/// row's height (the grid cell row, or an import preview row).
pub fn window(viewport_h: f32, scroll_y: f32, rows: usize, row_h: f32) -> Range<usize> {
    if rows == 0 {
        return 0..0;
    }
    let row = row_h;
    let scroll_y = scroll_y.max(0.0);
    let first = (scroll_y / row).floor() as usize;
    // A viewport of unknown height still shows its first row.
    let visible_end = ((scroll_y + viewport_h.max(row)) / row).ceil() as usize;
    let start = first.min(rows);
    let end = visible_end
        .saturating_add(OVERSCAN_ROWS)
        .min(rows)
        .max(start);
    start..end
}

/// A map that keeps at most [`BYTES_CACHE_ENTRIES`] entries and evicts the oldest inserted.
struct Fifo<K, V> {
    map: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K, V> Default for Fifo<K, V> {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl<K: Hash + Eq + Clone, V> Fifo<K, V> {
    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.get(key)
    }

    /// Inserts or replaces `key`, evicting the oldest keys past [`BYTES_CACHE_ENTRIES`].
    fn insert(&mut self, key: K, value: V) {
        if self.map.insert(key.clone(), value).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > BYTES_CACHE_ENTRIES {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

struct Remote {
    bytes: Fifo<String, Arc<[u8]>>,
    failed: HashSet<String>,
    pending: Option<String>,
    in_flight: bool,
}

/// What identifies a library file's bytes. A file replaced under the same name (delete, then
/// import) gets a new stamp, so its cached bytes and still are not reused.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// The stamp of the file on disk, or `None` when it is missing: nothing is read for it.
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp {
        len: meta.len(),
        modified: meta.modified().ok(),
    })
}

/// Library files read off the UI thread for still frames, keyed by path.
#[derive(Default)]
struct Files {
    bytes: Fifo<PathBuf, (Stamp, Arc<[u8]>)>,
    /// Paths whose read failed, with the stamp that failed; a changed file is read again.
    failed: HashMap<PathBuf, Stamp>,
    wanted: HashSet<PathBuf>,
    /// A read finished since `poll` last looked, so the view must run again.
    landed: bool,
}

/// The grid's shared decode and media-byte path. One instance lives in `AppState`.
pub struct Media {
    cache: ImageCache,
    waker: Waker,
    remote: RefCell<Remote>,
    files: Arc<Mutex<Files>>,
    /// Distinct media keys requested so far; tests assert off-screen items are absent.
    requested: RefCell<HashSet<String>>,
    /// The decode mode last requested per library path: `true` for an animation.
    modes: RefCell<HashMap<String, bool>>,
    /// Still handles by path and scale, with the stamp they were decoded from. Rune hashes an
    /// image's bytes on every `load_scaled`, so the view reuses a handle instead of asking again.
    stills: RefCell<Fifo<(PathBuf, u32), (Stamp, Image)>>,
}

impl Media {
    pub fn new(waker: Waker) -> Self {
        Self {
            cache: ImageCache::new(waker.clone()),
            waker,
            remote: RefCell::new(Remote {
                bytes: Fifo::default(),
                failed: HashSet::new(),
                pending: None,
                in_flight: false,
            }),
            files: Arc::new(Mutex::new(Files::default())),
            requested: RefCell::new(HashSet::new()),
            modes: RefCell::new(HashMap::new()),
            stills: RefCell::new(Fifo::default()),
        }
    }

    /// The image for one item, or `None` for the title fallback. `animated` decodes a library
    /// file's frames (the selected cell); otherwise a still shows its first frame only. A remote
    /// item whose bytes are not cached queues one lazy download and returns `None` until it lands.
    pub fn image(&self, item: &GifResult, scale: f32, animated: bool) -> Option<Image> {
        if let Some(path) = &item.file {
            return if animated {
                Some(self.local_image(path, scale))
            } else {
                self.still_image(path, scale)
            };
        }

        let url = item.thumb.url.trim();
        if url.is_empty() {
            return None;
        }

        let bytes = {
            let mut remote = self.remote.borrow_mut();
            if let Some(bytes) = remote.bytes.get(url).cloned() {
                Some(bytes)
            } else {
                if !remote.failed.contains(url) && remote.pending.is_none() && !remote.in_flight {
                    remote.pending = Some(url.to_string());
                }
                None
            }
        };
        let bytes = bytes?;
        self.note(&media_key(item));
        Some(self.cache.load(bytes))
    }

    /// The animated decode the view uses for a local file (and for import previews). Tests wait
    /// on it to paint the fixture.
    pub fn local_image(&self, path: &Path, scale: f32) -> Image {
        self.note(&format!("file:{}", path.display()));
        self.mark(path, true);
        self.cache.file(path, IMAGE_POINT_SIZE, scale)
    }

    fn mark(&self, path: &Path, animated: bool) {
        self.modes
            .borrow_mut()
            .insert(path.display().to_string(), animated);
    }

    /// A still first frame at cell size, from the file's bytes. Rune decodes only the first frame
    /// when a size is given, so the frames are never built. The bytes come from a background read
    /// that wakes the app, so `None` until the read lands. A missing file is never read.
    fn still_image(&self, path: &Path, scale: f32) -> Option<Image> {
        self.note(&format!("file:{}", path.display()));
        self.mark(path, false);
        let stamp = stamp(path)?;
        let key = (path.to_path_buf(), scale.to_bits());
        if let Some((cached, image)) = self.stills.borrow().get(&key)
            && *cached == stamp
        {
            return Some(image.clone());
        }
        let bytes = self.file_bytes(path, stamp)?;
        let image = self.cache.load_scaled(bytes, IMAGE_POINT_SIZE, scale);
        self.stills.borrow_mut().insert(key, (stamp, image.clone()));
        Some(image)
    }

    /// The file's bytes if already read at this stamp; otherwise starts one background read.
    fn file_bytes(&self, path: &Path, stamp: Stamp) -> Option<Arc<[u8]>> {
        let mut files = self.files.lock().expect("media files lock");
        if let Some((cached, bytes)) = files.bytes.get(path)
            && *cached == stamp
        {
            return Some(bytes.clone());
        }
        if files.failed.get(path) == Some(&stamp) {
            return None;
        }
        if files.wanted.insert(path.to_path_buf()) {
            let shared = self.files.clone();
            let waker = self.waker.clone();
            let path = path.to_path_buf();
            std::thread::spawn(move || {
                let read = std::fs::read(&path);
                let mut files = shared.lock().expect("media files lock");
                files.wanted.remove(&path);
                match read {
                    Ok(bytes) => {
                        files.bytes.insert(path, (stamp, bytes.into()));
                    }
                    Err(_) => {
                        files.failed.insert(path, stamp);
                    }
                }
                files.landed = true;
                drop(files);
                waker();
            });
        }
        None
    }

    /// Whether a background file read finished since the last call. `poll` returns this so the
    /// view runs again and paints the still.
    pub fn take_landed(&self) -> bool {
        std::mem::take(&mut self.files.lock().expect("media files lock").landed)
    }

    /// Library paths last requested as animations, sorted.
    pub fn animated_paths(&self) -> Vec<String> {
        self.paths_in_mode(true)
    }

    /// Library paths last requested as still frames, sorted.
    pub fn still_paths(&self) -> Vec<String> {
        self.paths_in_mode(false)
    }

    fn paths_in_mode(&self, animated: bool) -> Vec<String> {
        let mut paths: Vec<String> = self
            .modes
            .borrow()
            .iter()
            .filter(|(_, mode)| **mode == animated)
            .map(|(path, _)| path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// The remote thumbnail queued by the last view, marked in flight so no second request
    /// starts before it finishes. `poll` downloads it and calls [`Media::put_bytes`] or
    /// [`Media::fail`].
    pub fn pending(&self) -> Option<String> {
        let mut remote = self.remote.borrow_mut();
        let url = remote.pending.clone()?;
        remote.in_flight = true;
        Some(url)
    }

    /// Caches a downloaded thumbnail, evicting the oldest entries past [`BYTES_CACHE_ENTRIES`].
    pub fn put_bytes(&self, url: &str, bytes: impl Into<Arc<[u8]>>) {
        let mut remote = self.remote.borrow_mut();
        remote.pending = None;
        remote.in_flight = false;
        remote.failed.remove(url);
        remote.bytes.insert(url.to_string(), bytes.into());
    }

    /// Marks a thumbnail failed: its cell keeps the title fallback and is not retried.
    pub fn fail(&self, url: &str) {
        let mut remote = self.remote.borrow_mut();
        remote.pending = None;
        remote.in_flight = false;
        remote.failed.insert(url.to_string());
    }

    /// Distinct local paths and remote URLs whose image handle was requested, sorted.
    pub fn requested(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.requested.borrow().iter().cloned().collect();
        keys.sort();
        keys
    }

    fn note(&self, key: &str) {
        self.requested.borrow_mut().insert(key.to_string());
    }
}

/// A key tests can assert on: the file path for a local item, the thumbnail URL for a remote
/// one. Prefixed so a path and a URL never collide.
pub fn media_key(item: &GifResult) -> String {
    match (&item.file, item.thumb.url.as_str()) {
        (Some(path), _) => format!("file:{}", path.display()),
        (None, url) => format!("remote:{url}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row numbers the viewport covers at `scroll_y`.
    fn visible_rows(viewport_h: f32, scroll_y: f32) -> Range<usize> {
        let row = row_height();
        let first = (scroll_y / row).floor() as usize;
        let end = ((scroll_y + viewport_h) / row).ceil() as usize;
        first..end
    }

    #[test]
    fn window_starts_at_the_top_with_one_overscan_row_below() {
        let viewport = 2.0 * row_height();
        let range = window(viewport, 0.0, 10, row_height());
        let visible = visible_rows(viewport, 0.0);
        assert_eq!(range.start, 0);
        assert_eq!(range.end, visible.end + 1);
        assert_eq!(range, 0..visible.end + 1);
    }

    #[test]
    fn window_mid_scroll_starts_at_the_first_visible_row() {
        let scroll = 3.0 * row_height() + 10.0;
        let viewport = 2.0 * row_height();
        let range = window(viewport, scroll, 10, row_height());
        let visible = visible_rows(viewport, scroll);
        assert_eq!(range.start, visible.start);
        assert_eq!(range.end, visible.end + 1);
        assert!(range.contains(&visible.start));
        assert!(range.contains(&(visible.end - 1)));
    }

    #[test]
    fn window_clamps_at_the_last_page() {
        let rows = 5;
        let scroll = (rows - 1) as f32 * row_height();
        let range = window(row_height(), scroll, rows, row_height());
        assert_eq!(range.end, rows);
        assert_eq!(range.start, rows - 1);
    }

    #[test]
    fn a_viewport_shorter_than_a_row_still_shows_one_row_plus_overscan() {
        let range = window(10.0, 0.0, 3, row_height());
        assert_eq!(range, 0..2);
    }

    #[test]
    fn an_empty_library_has_no_window() {
        assert_eq!(window(720.0, 0.0, 0, row_height()), 0..0);
    }

    #[test]
    fn the_remote_cache_evicts_the_oldest_entry() {
        let media = Media::new(std::sync::Arc::new(|| {}));
        for index in 0..=BYTES_CACHE_ENTRIES {
            media.put_bytes(
                &format!("https://example.test/{index}.gif"),
                vec![index as u8],
            );
        }
        let remote = media.remote.borrow();
        assert_eq!(remote.bytes.map.len(), BYTES_CACHE_ENTRIES);
        assert!(remote.bytes.get("https://example.test/0.gif").is_none());
    }

    #[test]
    fn a_fifo_evicts_the_oldest_insertion_past_the_bound() {
        let mut fifo = Fifo::default();
        for index in 0..BYTES_CACHE_ENTRIES {
            fifo.insert(index, ());
        }
        fifo.insert(BYTES_CACHE_ENTRIES, ());
        assert_eq!(fifo.map.len(), BYTES_CACHE_ENTRIES);
        assert!(fifo.get(&0).is_none());
        assert!(fifo.get(&1).is_some());
    }
}
