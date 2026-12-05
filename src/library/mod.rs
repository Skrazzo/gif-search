//! The persistent local media library: the directory, its manifest and file naming.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

pub mod manifest;
pub mod paths;

pub use manifest::{Entry, Kind, MANIFEST_NAME, Manifest, Source};

use crate::command::CommandRunner;
use crate::imaging::{ImagingError, compress_gif, first_frame_webp};
use crate::klipy::{GifResult, GifSource, KlipyError};

/// GIFs above this size are re-encoded with ImageMagick on first save.
pub const MAX_GIF_BYTES: u64 = 500 * 1024;
/// Maximum width for a compressed GIF.
pub const COMPRESS_MAX_WIDTH: u32 = 380;
/// Palette size for a compressed GIF.
pub const COMPRESS_COLORS: u32 = 128;
/// Fuzz percentage for layer optimisation.
pub const COMPRESS_FUZZ: u32 = 5;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A failed GIF save. Every variant renders as a readable footer message.
#[derive(Debug)]
pub enum SaveError {
    Download(KlipyError),
    Library(LibraryError),
    Imaging(crate::imaging::ImagingError),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Download(error) => write!(f, "Could not download GIF: {error}"),
            SaveError::Library(error) => error.fmt(f),
            SaveError::Imaging(error) => write!(f, "Could not create image: {error}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<LibraryError> for SaveError {
    fn from(error: LibraryError) -> Self {
        SaveError::Library(error)
    }
}

/// Downloads, optionally compresses, and stores a GIF at the front of the library.
///
/// An already-registered variant is bumped without downloading or re-compressing. Compression
/// keeps the original bytes when `magick` fails, times out, or produces an empty/larger file.
pub fn save_gif(
    library: &mut Library,
    source: &dyn GifSource,
    result: &GifResult,
    runner: &dyn CommandRunner,
    added_at: u64,
) -> Result<Entry, SaveError> {
    if let Some(existing) = library.find(&result.id, Kind::Gif).cloned() {
        library.bump(&result.id, Kind::Gif)?;
        return Ok(existing);
    }

    let bytes = fetch_gif_bytes(source, runner, result, library.dir())?;

    let entry = library.add_bytes(
        &result.id,
        &result.title,
        Kind::Gif,
        result.copy.width,
        result.copy.height,
        Source::Remote,
        added_at,
        &bytes,
    )?;
    Ok(entry)
}

/// Downloads the copy tier and applies the first-save compression rule. Both the library save
/// and copy-once use this so they store exactly the same bytes.
pub fn fetch_gif_bytes(
    source: &dyn GifSource,
    runner: &dyn CommandRunner,
    result: &GifResult,
    dir: &Path,
) -> Result<Vec<u8>, SaveError> {
    let url = result.copy.url.trim();
    if url.is_empty() {
        return Err(SaveError::Download(KlipyError::message(
            "the result has no GIF to copy",
        )));
    }
    let original = source.download(url).map_err(SaveError::Download)?;
    if original.len() as u64 > MAX_GIF_BYTES {
        compress_or_original(dir, runner, &original).map_err(SaveError::Library)
    } else {
        Ok(original)
    }
}

/// Downloads (or reads a local library file), decodes the first frame, and encodes lossy WebP at
/// native size. Both the library save and copy-once use this.
pub fn fetch_image_bytes(
    source: &dyn GifSource,
    runner: &dyn CommandRunner,
    result: &GifResult,
    dir: &Path,
) -> Result<Vec<u8>, SaveError> {
    let original = match &result.file {
        Some(path) => std::fs::read(path).map_err(|source| {
            SaveError::Library(LibraryError::Io {
                path: path.clone(),
                source,
            })
        })?,
        None => {
            let url = result.copy.url.trim();
            if url.is_empty() {
                return Err(SaveError::Download(KlipyError::message(
                    "the result has no GIF to copy",
                )));
            }
            source.download(url).map_err(SaveError::Download)?
        }
    };

    let input = temp_path(dir, "first-frame-input.gif");
    let output = temp_path(dir, "first-frame.webp");
    std::fs::write(&input, &original).map_err(|source| {
        SaveError::Library(LibraryError::Io {
            path: input.clone(),
            source,
        })
    })?;

    let encoded = crate::imaging::first_frame_webp(runner, &input, &output)
        .map_err(SaveError::Imaging)
        .and_then(|()| {
            std::fs::read(&output).map_err(|source| {
                SaveError::Library(LibraryError::Io {
                    path: output.clone(),
                    source,
                })
            })
        });

    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let bytes = encoded?;
    if bytes.is_empty() {
        return Err(SaveError::Imaging(
            crate::imaging::ImagingError::EmptyOutput,
        ));
    }
    Ok(bytes)
}

/// Saves a first-frame WebP variant at the front of the library. The GIF and WebP variants of
/// one id are independent entries.
pub fn save_webp(
    library: &mut Library,
    source: &dyn GifSource,
    result: &GifResult,
    runner: &dyn CommandRunner,
    added_at: u64,
) -> Result<Entry, SaveError> {
    if let Some(existing) = library.find(&result.id, Kind::Webp).cloned() {
        library.bump(&result.id, Kind::Webp)?;
        return Ok(existing);
    }

    let bytes = fetch_image_bytes(source, runner, result, library.dir())?;
    let entry = library.add_bytes(
        &result.id,
        &result.title,
        Kind::Webp,
        result.copy.width,
        result.copy.height,
        Source::Remote,
        added_at,
        &bytes,
    )?;
    Ok(entry)
}

/// A file the import screen could not take. The batch counts it as skipped and continues.
#[derive(Debug)]
pub enum ImportError {
    Read { path: PathBuf, source: io::Error },
    Unsupported,
    Library(LibraryError),
    Imaging(ImagingError),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Read { path, source } => write!(f, "{}: {source}", path.display()),
            ImportError::Unsupported => write!(f, "unsupported file"),
            ImportError::Library(error) => error.fmt(f),
            ImportError::Imaging(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ImportError {}

/// Imports one file into the library and returns its manifest entry.
///
/// GIFs are copied as-is unless `compress` is set and the file is over [`MAX_GIF_BYTES`];
/// WebP stays as it is; PNG/JPEG become a first-frame WebP at native size. The source file is
/// only read. Name collisions get a numeric suffix through [`Library::add_bytes`].
pub fn import_file(
    library: &mut Library,
    runner: &dyn CommandRunner,
    path: &Path,
    compress: bool,
    added_at: u64,
) -> Result<Entry, ImportError> {
    let bytes = fs::read(path).map_err(|source| ImportError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let format = sniff(&bytes).ok_or(ImportError::Unsupported)?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or(ImportError::Unsupported)?;

    let (kind, stored) = match format {
        Format::Gif => {
            let stored = if compress && bytes.len() as u64 > MAX_GIF_BYTES {
                compress_or_original(library.dir(), runner, &bytes).map_err(ImportError::Library)?
            } else {
                bytes
            };
            (Kind::Gif, stored)
        }
        Format::Webp => (Kind::Webp, bytes),
        Format::Png | Format::Jpeg => {
            let stored = first_frame_bytes(library.dir(), runner, &bytes)?;
            (Kind::Webp, stored)
        }
    };

    let id = library.unique_import_id(stem, kind);
    library
        .add_bytes(&id, &id, kind, 0, 0, Source::Import, added_at, &stored)
        .map_err(ImportError::Library)
}

/// Decodes a picture's first frame into a native-size WebP through ImageMagick.
fn first_frame_bytes(
    dir: &Path,
    runner: &dyn CommandRunner,
    original: &[u8],
) -> Result<Vec<u8>, ImportError> {
    let input = temp_path(dir, "import-input.gif");
    let output = temp_path(dir, "import.webp");
    fs::write(&input, original).map_err(|source| {
        ImportError::Library(LibraryError::Io {
            path: input.clone(),
            source,
        })
    })?;

    let encoded = first_frame_webp(runner, &input, &output)
        .map_err(ImportError::Imaging)
        .and_then(|()| {
            fs::read(&output).map_err(|source| {
                ImportError::Library(LibraryError::Io {
                    path: output.clone(),
                    source,
                })
            })
        });

    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&output);
    let bytes = encoded?;
    if bytes.is_empty() {
        return Err(ImportError::Imaging(ImagingError::EmptyOutput));
    }
    Ok(bytes)
}

fn compress_or_original(
    dir: &Path,
    runner: &dyn CommandRunner,
    original: &[u8],
) -> Result<Vec<u8>, LibraryError> {
    let input = temp_path(dir, "gif");
    let output = temp_path(dir, "compressed.gif");
    std::fs::write(&input, original).map_err(|source| LibraryError::Io {
        path: input.clone(),
        source,
    })?;

    let compressed = compress_gif(runner, &input, &output)
        .ok()
        .and_then(|()| std::fs::read(&output).ok())
        .filter(|bytes| !bytes.is_empty() && bytes.len() < original.len());

    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);

    Ok(compressed.unwrap_or_else(|| original.to_vec()))
}

/// A unique temp path inside `dir`, for same-directory atomic writes and compression.
pub fn temp_path(dir: &Path, label: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(
        ".gif-search-{}.{unique}.{label}",
        std::process::id()
    ))
}

/// A library problem that must reach the user with the path.
#[derive(Debug)]
pub enum LibraryError {
    Io { path: PathBuf, source: io::Error },
    Manifest(manifest::ManifestError),
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LibraryError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            LibraryError::Manifest(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<manifest::ManifestError> for LibraryError {
    fn from(error: manifest::ManifestError) -> Self {
        LibraryError::Manifest(error)
    }
}

/// An opened library directory with its manifest in memory.
#[derive(Clone, Debug)]
pub struct Library {
    dir: PathBuf,
    manifest: Manifest,
}

impl Library {
    /// Creates the directory if needed and loads `manifest.json` (empty when absent).
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, LibraryError> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir).map_err(|source| LibraryError::Io {
            path: dir.clone(),
            source,
        })?;
        let manifest_path = dir.join(MANIFEST_NAME);
        let manifest = Manifest::load(&manifest_path)?;
        if !manifest_path.exists() {
            manifest.save(&manifest_path)?;
        }
        Ok(Self { dir, manifest })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self) -> &[Entry] {
        &self.manifest.entries
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.dir.join(MANIFEST_NAME)
    }

    pub fn path_for(&self, entry: &Entry) -> PathBuf {
        self.dir.join(&entry.file)
    }

    pub fn find(&self, id: &str, kind: Kind) -> Option<&Entry> {
        self.manifest.find(id, kind)
    }

    /// A `file://` URL for one entry, percent-encoded for spaces and reserved characters.
    pub fn url(&self, entry: &Entry) -> String {
        file_url(&self.path_for(entry))
    }

    /// Self-heals the manifest: drops entries whose file vanished and registers media files
    /// copied into the directory by hand. New files are newest-mtime first; equal mtimes break
    /// by file name. Undecodable/unknown files are ignored.
    pub fn scan(&mut self) -> Result<bool, LibraryError> {
        let old = self.manifest.entries.clone();

        let mut present = HashSet::new();
        let entries: Vec<_> = std::fs::read_dir(&self.dir)
            .map_err(|source| LibraryError::Io {
                path: self.dir.clone(),
                source,
            })?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        for path in &entries {
            if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                present.insert(name.to_string());
            }
        }

        let mut survivors: Vec<Entry> = old
            .iter()
            .filter(|entry| present.contains(&entry.file))
            .cloned()
            .collect();
        let known: HashSet<String> = survivors.iter().map(|entry| entry.file.clone()).collect();

        let mut fresh = Vec::new();
        for path in entries {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name == MANIFEST_NAME || name.starts_with('.') || known.contains(name) {
                continue;
            }
            let Some(kind) = detect_file(&path) else {
                continue;
            };
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let added_at = modified_millis(&path);
            fresh.push(Entry {
                id: id.to_string(),
                title: id.to_string(),
                file: name.to_string(),
                kind,
                width: 0,
                height: 0,
                source: Source::Import,
                added_at,
            });
        }

        fresh.sort_by(|a, b| {
            b.added_at
                .cmp(&a.added_at)
                .then_with(|| a.file.cmp(&b.file))
        });
        fresh.append(&mut survivors);
        self.manifest.entries = fresh;

        let changed = self.manifest.entries != old;
        if changed {
            self.save_manifest()?;
        }
        Ok(changed)
    }

    /// Adds a new media file and its manifest entry at the front. An already-registered
    /// id/variant is bumped instead of being written or duplicated.
    #[allow(clippy::too_many_arguments)]
    pub fn add_bytes(
        &mut self,
        id: &str,
        title: &str,
        kind: Kind,
        width: u32,
        height: u32,
        source: Source,
        added_at: u64,
        bytes: &[u8],
    ) -> Result<Entry, LibraryError> {
        if let Some(existing) = self.manifest.find(id, kind).cloned() {
            if self.manifest.bump(id, kind) {
                self.save_manifest()?;
            }
            return Ok(existing);
        }

        let file = self.unique_file(id, kind);
        let path = self.dir.join(&file);
        write_atomic(&path, bytes)?;

        let entry = Entry {
            id: id.to_string(),
            title: title.to_string(),
            file,
            kind,
            width,
            height,
            source,
            added_at,
        };
        self.manifest.insert_front(entry.clone());
        if let Err(error) = self.save_manifest() {
            let _ = fs::remove_file(&path);
            self.manifest.remove(id, kind);
            return Err(error);
        }
        Ok(entry)
    }

    /// Moves one variant to the front of the recency order.
    pub fn bump(&mut self, id: &str, kind: Kind) -> Result<bool, LibraryError> {
        if self.manifest.bump(id, kind) {
            self.save_manifest()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Removes one variant and its file. The other variant of the same id survives.
    ///
    /// The file goes first, then the manifest is saved, and only then is memory updated, so a
    /// failure leaves the in-memory library unchanged. A file that is already missing counts as
    /// deleted.
    pub fn delete(&mut self, id: &str, kind: Kind) -> Result<bool, LibraryError> {
        let Some(entry) = self.manifest.find(id, kind).cloned() else {
            return Ok(false);
        };
        let path = self.dir.join(&entry.file);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(LibraryError::Io { path, source }),
        }
        let mut next = self.manifest.clone();
        next.remove(id, kind);
        next.save(&self.manifest_path())?;
        self.manifest = next;
        Ok(true)
    }

    fn save_manifest(&self) -> Result<(), LibraryError> {
        self.manifest.save(&self.manifest_path())?;
        Ok(())
    }

    /// A new import id that does not collide with an existing variant, so two files with the
    /// same name become `photo` and `photo-1`.
    fn unique_import_id(&self, stem: &str, kind: Kind) -> String {
        let mut candidate = stem.to_string();
        let mut suffix = 1u32;
        while self.manifest.find(&candidate, kind).is_some() {
            candidate = format!("{stem}-{suffix}");
            suffix += 1;
        }
        candidate
    }

    fn unique_file(&self, id: &str, kind: Kind) -> String {
        let stem = safe_stem(id);
        let extension = kind.extension();
        let mut candidate = format!("{stem}.{extension}");
        let mut suffix = 1u32;
        while self
            .manifest
            .entries
            .iter()
            .any(|entry| entry.file == candidate)
            || self.dir.join(&candidate).exists()
        {
            candidate = format!("{stem}-{suffix}.{extension}");
            suffix += 1;
        }
        candidate
    }
}

/// A flat file stem: a single normal path component is preserved (imported names keep spaces
/// and punctuation), anything that could escape the directory is reduced to safe characters.
pub fn safe_stem(id: &str) -> String {
    let path = Path::new(id);
    if id != "." && id != ".." && path.file_name().and_then(|name| name.to_str()) == Some(id) {
        return id.to_string();
    }

    let safe: String = id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.trim_matches('_').is_empty() {
        "media".to_string()
    } else {
        safe
    }
}

/// Media formats the startup scan can identify from magic bytes alone (no `magick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gif,
    Webp,
    Png,
    Jpeg,
}

/// Detects a media format from its first bytes.
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(Format::Gif);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(Format::Webp);
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(Format::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(Format::Jpeg);
    }
    None
}

fn detect_file(path: &Path) -> Option<Kind> {
    let mut header = [0u8; 12];
    let mut file = fs::File::open(path).ok()?;
    let read = file.read(&mut header).ok()?;
    match sniff(&header[..read])? {
        Format::Gif => Some(Kind::Gif),
        Format::Webp => Some(Kind::Webp),
        Format::Png | Format::Jpeg => None,
    }
}

fn modified_millis(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// The characters a `file://` URL must escape beyond ordinary path separators.
const URL_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'%')
    .add(b'&')
    .add(b';')
    .add(b'$');

/// An absolute path as a percent-encoded `file://` URL.
pub fn file_url(path: &Path) -> String {
    let raw = path.to_string_lossy();
    format!("file://{}", utf8_percent_encode(&raw, URL_SET))
}

/// Writes bytes through a temp file in the same directory, then renames into place.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), LibraryError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| LibraryError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }

    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_string());
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".{name}.{}.{unique}.tmp", std::process::id()));

    let result = fs::write(&temp, bytes)
        .and_then(|()| fs::rename(&temp, path))
        .map_err(|source| LibraryError::Io {
            path: path.to_path_buf(),
            source,
        });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
