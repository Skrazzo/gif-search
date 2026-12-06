//! The one media path: decode and fetch only what the visible grid window shows.
//!
//! Every screen with media (home, search, import) goes through [`Media`]. Cells ask for
//! an image handle; a cell outside the window is never asked for, so Rune's cache never decodes
//! it, and a remote thumbnail is fetched lazily, at most one request at a time. Animations decode
//! at the size they are drawn and stream past [`STREAM_ANIMATIONS_OVER`].
//!
//! This module is the only place allowed to call `ImageCache` decodes or
//! `El::on_scroll_offset` (see `tests/single_media_path.rs`).

use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use rune::{Image, ImageCache, ImageId, ImageLimits, Waker};

use crate::klipy::GifResult;
use crate::ui::grid::{CAPTION_GAP, CAPTION_HEIGHT, GUTTER, side};

/// Visible rows kept below the viewport, so a scroll of a few points into the next row does
/// not decode it a frame late.
pub const OVERSCAN_ROWS: usize = 1;

/// The most media byte arrays kept for reuse (remote thumbnails and library files); the oldest is
/// evicted first.
pub const BYTES_CACHE_ENTRIES: usize = 64;

/// The most decoded pixels kept for reuse, summed with [`Image::decoded_bytes`]. Only handles the
/// last view did not request are evicted, least recently used first, so a screen that needs more
/// still keeps all of it. Scrolling away and back must not decode the same cell again.
pub const DECODE_BUDGET_BYTES: usize = 128 * 1024 * 1024;

/// Decoded bytes (mips included) above which an animation streams: Rune keeps frame 0, the
/// encoded bytes and at most two decoded frames, decoding the rest on its shared `rune-anim`
/// thread as it plays. Below it every frame stays decoded. The trade, measured on a search page
/// of about 20 animated cells: each fully decoded GIF costs about 8 MB, each streamed one under
/// 1% of a core while it plays. 4 MiB used 17% CPU and 120 MB; 8 MiB used 11% and 184 MB.
pub const STREAM_ANIMATIONS_OVER: u64 = 4 * 1024 * 1024;

/// The limits for an animated decode: fitted to the cell, streamed past [`STREAM_ANIMATIONS_OVER`].
fn animation_limits() -> ImageLimits {
    ImageLimits::new().with_stream_animations_over(STREAM_ANIMATIONS_OVER)
}

/// The height of one grid row in a grid `width` wide: the square box, its caption and the
/// gutter below.
pub fn row_height(width: f32, min_side: u32) -> f32 {
    side(width, min_side) + CAPTION_GAP + CAPTION_HEIGHT + GUTTER
}

/// The rows whose media must be ready: everything intersecting the viewport, plus
/// [`OVERSCAN_ROWS`] below. `scroll_y` is the viewport's vertical offset; `row_h` is one
/// row's height.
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

/// A decoded handle cached for reuse: what it was decoded from and the file stamp (if local).
struct DecodedEntry {
    stamp: Option<Stamp>,
    image: Image,
    /// The [`Decoded::commit`] that last requested this handle.
    touched: u64,
}

/// The key a retained decode is cached under: a library file or remote thumbnail, plus the
/// pixel size it was decoded for ([`max_px`]), so one file drawn at two sizes (a resized window)
/// gets separate decodes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum DecodeKey {
    File(PathBuf, u32),
    Remote(String, u32),
}

/// The longest side, in pixels, a scaled decode fits: Rune's `ceil(size_pt * scale)`.
fn max_px(size_pt: f32, scale: f32) -> u32 {
    (size_pt * scale).ceil() as u32
}

/// A least-recently-used cache of decoded handles, bounded by decoded pixel bytes. A cell that
/// scrolls back into view reuses its handle instead of asking Rune to decode it again.
#[derive(Default)]
struct Decoded {
    map: HashMap<DecodeKey, DecodedEntry>,
    order: VecDeque<DecodeKey>,
    /// The view commit now requesting handles; [`Decoded::sweep`] ends it.
    commit: u64,
}

impl Decoded {
    fn get(&mut self, key: &DecodeKey) -> Option<&DecodedEntry> {
        let entry = self.map.get_mut(key)?;
        entry.touched = self.commit;
        if let Some(position) = self.order.iter().position(|cached| cached == key)
            && let Some(touched) = self.order.remove(position)
        {
            self.order.push_back(touched);
        }
        self.map.get(key)
    }

    fn insert(&mut self, key: DecodeKey, stamp: Option<Stamp>, image: Image) {
        let entry = DecodedEntry {
            stamp,
            image,
            touched: self.commit,
        };
        if self.map.insert(key.clone(), entry).is_none() {
            self.order.push_back(key);
        }
    }

    fn remove(&mut self, key: &DecodeKey) {
        self.map.remove(key);
        if let Some(position) = self.order.iter().position(|cached| cached == key) {
            self.order.remove(position);
        }
    }

    /// Decoded pixels retained, counting a shared decode once (Rune deduplicates by content) and
    /// skipping pending or failed decodes, which report zero.
    fn decoded_bytes(&self) -> usize {
        let mut seen = HashSet::new();
        self.map
            .values()
            .filter(|entry| seen.insert(entry.image.id()))
            .map(|entry| entry.image.decoded_bytes())
            .sum()
    }

    /// Ends the current view commit: drops least recently used handles it did not request until
    /// the retained pixels fit the budget. Runs between commits, never on access, because only
    /// then is the whole set a view wants known; evicting a handle a visible cell still wants
    /// makes the next view decode it again, endlessly. Does nothing when no view requested a
    /// handle since the last sweep (the view did not run), so idle frames evict nothing.
    fn sweep(&mut self) {
        let wanted = |decoded: &Self, key: &DecodeKey| {
            decoded
                .map
                .get(key)
                .is_some_and(|entry| entry.touched == decoded.commit)
        };
        // Requested handles move to the back, so the back says whether a view ran.
        if !self.order.back().is_some_and(|key| wanted(self, key)) {
            return;
        }
        while self.decoded_bytes() > DECODE_BUDGET_BYTES
            && let Some(oldest) = self.order.front()
            && !wanted(self, oldest)
        {
            let oldest = oldest.clone();
            self.order.pop_front();
            self.map.remove(&oldest);
        }
        self.commit += 1;
    }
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
    /// Still handles by path and decoded pixel size, with the stamp they were decoded from. Rune hashes an
    /// image's bytes on every `load_scaled`, so the view reuses a handle instead of asking again.
    stills: RefCell<Fifo<(PathBuf, u32), (Stamp, Image)>>,
    /// Animated local decodes and remote thumbnails, kept across frames and scroll moves.
    decoded: RefCell<Decoded>,
    /// Fresh decodes performed by [`Media::cached_decode`]; a cache hit does not count.
    decodes: Cell<u64>,
    /// Retained decodes (animated and stills) seen ready by the last
    /// [`Media::take_decodes_landed`], so `poll` reports each one that lands once.
    ready_seen: RefCell<HashSet<ImageId>>,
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
            decoded: RefCell::new(Decoded::default()),
            decodes: Cell::new(0),
            ready_seen: RefCell::new(HashSet::new()),
        }
    }

    /// The image for one item, fitted to `size_pt` square (the size its cell draws it), or
    /// `None` for an empty box. `animated` decodes a library file's frames (the selected cell);
    /// otherwise a still shows its first frame only. A remote item whose bytes are not cached
    /// queues one lazy download and returns `None` until it lands.
    pub fn image(
        &self,
        item: &GifResult,
        size_pt: f32,
        scale: f32,
        animated: bool,
    ) -> Option<Image> {
        if let Some(path) = &item.file {
            return if animated {
                Some(self.local_image(path, size_pt, scale))
            } else {
                self.still_image(path, size_pt, scale)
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
        Some(self.cached_decode(
            DecodeKey::Remote(url.to_string(), max_px(size_pt, scale)),
            None,
            || {
                self.cache
                    .load_scaled_with_limits(bytes, size_pt, scale, animation_limits())
            },
        ))
    }

    /// The animated decode the grid uses for a local file, at the cell's `size_pt`. Tests wait
    /// on it to paint the fixture.
    pub fn local_image(&self, path: &Path, size_pt: f32, scale: f32) -> Image {
        self.animated_file(path, size_pt, scale)
    }

    /// A local file's animated decode, fitted to `size_pt` square at `scale`.
    fn animated_file(&self, path: &Path, size_pt: f32, scale: f32) -> Image {
        self.note(&format!("file:{}", path.display()));
        self.mark(path, true);
        self.cached_decode(
            DecodeKey::File(path.to_path_buf(), max_px(size_pt, scale)),
            stamp(path),
            || {
                self.cache
                    .file_scaled_with_limits(path, size_pt, scale, animation_limits())
            },
        )
    }

    /// Whether this item's media is still on its way (a background read or a thumbnail download),
    /// so its cell should show `Loading...`. A missing file or a failed read/download is not pending:
    /// the cell shows the title fallback.
    pub fn is_pending(&self, item: &GifResult) -> bool {
        if let Some(path) = &item.file {
            let Some(stamp) = stamp(path) else {
                return false;
            };
            let files = self.files.lock().expect("media files lock");
            let cached = files
                .bytes
                .get(path)
                .is_some_and(|(cached, _)| *cached == stamp);
            !cached && files.failed.get(path) != Some(&stamp)
        } else {
            let url = item.thumb.url.trim();
            if url.is_empty() {
                return false;
            }
            let remote = self.remote.borrow();
            remote.bytes.get(url).is_none() && !remote.failed.contains(url)
        }
    }

    /// The one retained decode path: reuse the handle at this key while its stamp matches, or
    /// decode now and remember it. A changed file stamp drops the stale handle first, so Rune
    /// decodes the new bytes rather than handing back the old picture.
    fn cached_decode(
        &self,
        key: DecodeKey,
        stamp: Option<Stamp>,
        decode: impl FnOnce() -> Image,
    ) -> Image {
        let mut decoded = self.decoded.borrow_mut();
        if let Some((cached_stamp, image)) = decoded
            .get(&key)
            .map(|entry| (entry.stamp, entry.image.clone()))
        {
            if cached_stamp == stamp {
                return image;
            }
            // Drop the stale handle before decoding: Rune shares a file decode by path while
            // any handle is alive, so the old picture would come back otherwise.
            decoded.remove(&key);
            drop(image);
        }
        let image = decode();
        self.decodes.set(self.decodes.get() + 1);
        decoded.insert(key, stamp, image.clone());
        image
    }

    /// Fresh decodes performed so far; a cache hit does not count. Tests use it to prove a
    /// scrolled-back cell reuses its handle.
    pub fn decodes(&self) -> u64 {
        self.decodes.get()
    }

    fn mark(&self, path: &Path, animated: bool) {
        self.modes
            .borrow_mut()
            .insert(path.display().to_string(), animated);
    }

    /// A still first frame at `size_pt`, from the file's bytes. Rune decodes only the first frame
    /// when a size is given, so the frames are never built. The bytes come from a background read
    /// that wakes the app, so `None` until the read lands. A missing file is never read.
    fn still_image(&self, path: &Path, size_pt: f32, scale: f32) -> Option<Image> {
        self.note(&format!("file:{}", path.display()));
        self.mark(path, false);
        let stamp = stamp(path)?;
        let key = (path.to_path_buf(), max_px(size_pt, scale));
        if let Some((cached, image)) = self.stills.borrow().get(&key)
            && *cached == stamp
        {
            return Some(image.clone());
        }
        let bytes = self.file_bytes(path, stamp)?;
        let image = self.cache.load_scaled(bytes, size_pt, scale);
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

    /// The app's waker, for other background work that must repaint when it finishes.
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Whether a background file read finished since the last call. `poll` returns this so the
    /// view runs again and paints the still.
    pub fn take_landed(&self) -> bool {
        std::mem::take(&mut self.files.lock().expect("media files lock").landed)
    }

    /// Whether a decode finished since the last call. `poll` returns this so the view swaps a
    /// cell's `Loading...` for the image without waiting for another input event. A failed decode
    /// counts as landed: its cell falls back to the title.
    ///
    /// `poll` runs between view commits, so this also trims retained decodes the last view did
    /// not request back to [`DECODE_BUDGET_BYTES`]. Pending decodes count zero bytes; once they
    /// land, the change reported here re-runs the view and the next call checks the budget again.
    /// A landing is a handle ready now that was not ready last call, so one evicted in the same
    /// sweep cannot hide it.
    pub fn take_decodes_landed(&self) -> bool {
        self.decoded.borrow_mut().sweep();
        let decoded = self.decoded.borrow();
        let stills = self.stills.borrow();
        let ready: HashSet<ImageId> = (decoded.map.values().map(|entry| &entry.image))
            .chain(stills.map.values().map(|(_, image)| image))
            .filter(|image| image.is_ready())
            .map(Image::id)
            .collect();
        let mut seen = self.ready_seen.borrow_mut();
        let changed = !ready.is_subset(&seen);
        *seen = ready;
        changed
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
    use crate::config::DEFAULT_GRID_MIN_SIDE;
    use proptest::prelude::*;

    proptest! {
        /// The window stays inside the grid, always covers the rows the viewport shows, and
        /// never grows past the viewport plus the overscan.
        #[test]
        fn the_window_covers_exactly_the_visible_rows(
            viewport_h in 0.0f32..3000.0,
            scroll_y in -100.0f32..20_000.0,
            rows in 0usize..200,
            row_h in 1.0f32..800.0,
        ) {
            let range = window(viewport_h, scroll_y, rows, row_h);
            prop_assert!(range.start <= range.end && range.end <= rows, "{range:?}");
            let top = scroll_y.max(0.0);
            let first = (top / row_h) as usize;
            if first < rows {
                prop_assert!(range.contains(&first), "the top row {first} is in {range:?}");
                let last = (((top + viewport_h) / row_h).ceil() as usize).saturating_sub(1).min(rows - 1);
                prop_assert!(range.contains(&last), "the bottom row {last} is in {range:?}");
            }
            let most = (viewport_h.max(row_h) / row_h).ceil() as usize + 1 + OVERSCAN_ROWS;
            prop_assert!(range.len() <= most, "{range:?} is more than {most} rows");
        }
    }

    /// The row numbers the viewport covers at `scroll_y`.
    fn visible_rows(viewport_h: f32, scroll_y: f32) -> Range<usize> {
        let row = row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
        let first = (scroll_y / row).floor() as usize;
        let end = ((scroll_y + viewport_h) / row).ceil() as usize;
        first..end
    }

    #[test]
    fn window_starts_at_the_top_with_one_overscan_row_below() {
        let viewport = 2.0 * row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
        let range = window(
            viewport,
            0.0,
            10,
            row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
        let visible = visible_rows(viewport, 0.0);
        assert_eq!(range.start, 0);
        assert_eq!(range.end, visible.end + 1);
        assert_eq!(range, 0..visible.end + 1);
    }

    #[test]
    fn window_mid_scroll_starts_at_the_first_visible_row() {
        let scroll = 3.0 * row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE) + 10.0;
        let viewport = 2.0 * row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
        let range = window(
            viewport,
            scroll,
            10,
            row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
        let visible = visible_rows(viewport, scroll);
        assert_eq!(range.start, visible.start);
        assert_eq!(range.end, visible.end + 1);
        assert!(range.contains(&visible.start));
        assert!(range.contains(&(visible.end - 1)));
    }

    #[test]
    fn window_clamps_at_the_last_page() {
        let rows = 5;
        let scroll =
            (rows - 1) as f32 * row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE);
        let range = window(
            row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
            scroll,
            rows,
            row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
        assert_eq!(range.end, rows);
        assert_eq!(range.start, rows - 1);
    }

    #[test]
    fn a_viewport_shorter_than_a_row_still_shows_one_row_plus_overscan() {
        let range = window(
            10.0,
            0.0,
            3,
            row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE),
        );
        assert_eq!(range, 0..2);
    }

    #[test]
    fn an_empty_library_has_no_window() {
        assert_eq!(
            window(
                720.0,
                0.0,
                0,
                row_height(crate::app::WINDOW_SIZE.0, DEFAULT_GRID_MIN_SIDE)
            ),
            0..0
        );
    }

    #[test]
    fn touching_a_decoded_key_makes_it_the_most_recent() {
        let media = Media::new(std::sync::Arc::new(|| {}));
        let image = media.cache.rgba(1, 1, vec![0, 0, 0, 0]);
        let mut decoded = Decoded::default();
        let a = DecodeKey::Remote("a".to_string(), 0);
        let b = DecodeKey::Remote("b".to_string(), 0);
        decoded.insert(a.clone(), None, image.clone());
        decoded.insert(b.clone(), None, image);

        decoded.get(&a);

        assert_eq!(decoded.order.front(), Some(&b), "b is now least recent");
        assert_eq!(decoded.order.back(), Some(&a), "a was touched");
    }

    #[test]
    fn removing_a_decoded_key_drops_it_everywhere() {
        let media = Media::new(std::sync::Arc::new(|| {}));
        let image = media.cache.rgba(1, 1, vec![0, 0, 0, 0]);
        let mut decoded = Decoded::default();
        let a = DecodeKey::Remote("a".to_string(), 0);
        decoded.insert(a.clone(), None, image.clone());
        decoded.insert(DecodeKey::Remote("b".to_string(), 0), None, image);

        decoded.remove(&a);

        assert!(decoded.map.get(&a).is_none(), "the handle is dropped");
        assert!(!decoded.order.contains(&a), "the order forgets it too");
    }

    /// Requests a decoded 256×256 RGBA handle for `seed` through the retained decode path; each
    /// seed is distinct content, so Rune decodes it separately.
    fn decode_seed(media: &Media, seed: usize) -> Image {
        let side = 256u32;
        let key = DecodeKey::Remote(format!("https://example.test/{seed}.gif"), 0);
        let image = media.cached_decode(key, None, || {
            let mut rgba = vec![0u8; (side * side * 4) as usize];
            rgba[..8].copy_from_slice(&seed.to_le_bytes());
            media.cache.rgba(side, side, rgba)
        });
        image.wait().unwrap();
        image
    }

    /// Decoded bytes of one [`decode_seed`] handle, measured on a throwaway `Media`.
    fn seed_bytes() -> usize {
        let bytes = decode_seed(&Media::new(std::sync::Arc::new(|| {})), 0).decoded_bytes();
        assert!(bytes > 0);
        bytes
    }

    #[test]
    fn decoded_handles_evict_to_the_pixel_budget() {
        let media = Media::new(std::sync::Arc::new(|| {}));
        let count = DECODE_BUDGET_BYTES / seed_bytes() + 2;
        for index in 0..count {
            decode_seed(&media, index);
        }
        // The commit that requested every handle ends: its own handles are never evicted.
        media.take_decodes_landed();
        assert_eq!(media.decoded.borrow().map.len(), count);

        // The next commit requests only the newest, so the sweep after it trims the rest.
        let decodes = media.decodes();
        decode_seed(&media, count - 1);
        assert_eq!(
            media.decodes(),
            decodes,
            "the newest decode is still retained"
        );
        media.take_decodes_landed();

        let decoded = media.decoded.borrow();
        assert!(
            decoded.decoded_bytes() <= DECODE_BUDGET_BYTES,
            "retained pixels {} exceed the budget",
            decoded.decoded_bytes()
        );
        assert!(decoded.map.len() < count, "the oldest decodes were evicted");
        assert!(
            decoded.map.len() > 1,
            "a cache under the budget keeps more than one handle"
        );
    }

    #[test]
    fn a_decode_landing_in_the_sweep_that_evicts_another_still_repaints() {
        let media = Media::new(std::sync::Arc::new(|| {}));
        let fill = DECODE_BUDGET_BYTES / seed_bytes();
        for index in 0..fill {
            decode_seed(&media, index);
        }
        assert!(media.take_decodes_landed(), "the first decodes landed");

        // The next commit wants one new cell; it lands before `poll`, whose sweep evicts one
        // old handle, so the count of ready handles is unchanged.
        decode_seed(&media, fill);
        let landed = media.take_decodes_landed();
        assert_eq!(
            media.decoded.borrow().map.len(),
            fill,
            "the setup evicts exactly one handle in the same sweep"
        );
        assert!(
            landed,
            "the new decode swaps its `Loading...` for the image"
        );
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
