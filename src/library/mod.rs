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
/// When the best result so far (the original, if the first pass did not beat it) is above this
/// size, the original is re-encoded with the `STRONG_*` settings.
pub const STRONG_COMPRESS_ABOVE_BYTES: u64 = 1536 * 1024;
/// Maximum width for the second, stronger compression pass.
pub const STRONG_COMPRESS_MAX_WIDTH: u32 = 280;
/// Palette size for the second, stronger compression pass.
pub const STRONG_COMPRESS_COLORS: u32 = 64;
/// Fuzz percentage for the second, stronger compression pass.
pub const STRONG_COMPRESS_FUZZ: u32 = 10;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A failed save or import. Every variant renders as a readable footer message; an import
/// failure is only counted as skipped.
#[derive(Debug)]
pub enum SaveError {
    Download(KlipyError),
    Library(LibraryError),
    Imaging(ImagingError),
    /// Not a GIF, WebP, PNG or JPEG.
    Unsupported,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Download(error) => write!(f, "Could not download GIF: {error}"),
            SaveError::Library(error) => error.fmt(f),
            SaveError::Imaging(error) => {
                write!(f, "{}: {error}", crate::app::STATUS_IMAGE_FAILED)
            }
            SaveError::Unsupported => write!(f, "unsupported file"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<LibraryError> for SaveError {
    fn from(error: LibraryError) -> Self {
        SaveError::Library(error)
    }
}

/// Fetches a search result as `kind` (see [`fetch`]) and stores it at the front of the library.
///
/// An already-registered variant is bumped without downloading or re-encoding. The GIF and WebP
/// variants of one id are independent entries.
pub fn save(
    kind: Kind,
    library: &mut Library,
    source: &dyn GifSource,
    result: &GifResult,
    runner: &dyn CommandRunner,
    added_at: u64,
) -> Result<Entry, SaveError> {
    if let Some(existing) = library.find(&result.id, kind).cloned() {
        library.bump(&result.id, kind)?;
        return Ok(existing);
    }

    let prepared = fetch(kind, source, runner, result, library.dir())?;
    let entry = library.add_bytes(
        &result.id,
        &result.title,
        kind,
        result.copy.width,
        result.copy.height,
        Source::Remote,
        added_at,
        prepared.compression_failed,
        &prepared.bytes,
    )?;
    Ok(entry)
}

/// A search result's bytes as `kind`: the copy tier for a GIF, compressed when over
/// [`MAX_GIF_BYTES`] (keeping the smallest non-empty pass that beats the original; while the
/// best so far is over [`STRONG_COMPRESS_ABOVE_BYTES`] a stronger second pass runs from the
/// original, and when none beats it the original is kept with `compression_failed`), or a
/// first-frame WebP at native size. The library save and copy-once share it, so they store
/// exactly the same bytes.
pub fn fetch(
    kind: Kind,
    source: &dyn GifSource,
    runner: &dyn CommandRunner,
    result: &GifResult,
    dir: &Path,
) -> Result<Prepared, SaveError> {
    match kind {
        Kind::Gif => fetch_gif_bytes(source, runner, result, dir),
        Kind::Webp => Ok(Prepared {
            format: Format::Webp,
            bytes: fetch_image_bytes(source, runner, result, dir)?,
            compression_failed: false,
        }),
    }
}

/// Downloads the copy tier and applies the first-save compression rule.
fn fetch_gif_bytes(
    source: &dyn GifSource,
    runner: &dyn CommandRunner,
    result: &GifResult,
    dir: &Path,
) -> Result<Prepared, SaveError> {
    let original = download(source, result)?;
    if original.len() as u64 > MAX_GIF_BYTES {
        Ok(compress_or_original(dir, runner, &original)?)
    } else {
        Ok(Prepared {
            format: Format::Gif,
            bytes: original,
            compression_failed: false,
        })
    }
}

/// Downloads (or reads a local library file), decodes the first frame, and encodes lossy WebP at
/// native size.
fn fetch_image_bytes(
    source: &dyn GifSource,
    runner: &dyn CommandRunner,
    result: &GifResult,
    dir: &Path,
) -> Result<Vec<u8>, SaveError> {
    let original = match &result.file {
        Some(path) => fs::read(path).map_err(io_at(path))?,
        None => download(source, result)?,
    };
    first_frame_bytes(dir, runner, &original)
}

/// The bytes of a search result's copy tier.
fn download(source: &dyn GifSource, result: &GifResult) -> Result<Vec<u8>, SaveError> {
    let url = result.copy.url.trim();
    if url.is_empty() {
        return Err(SaveError::Download(KlipyError::message(
            "the result has no GIF to copy",
        )));
    }
    source.download(url).map_err(SaveError::Download)
}

/// Imports one file into the library and returns its manifest entry.
///
/// The file goes through [`prepare_file`]; the source file is only read. Name collisions get a
/// numeric suffix through [`Library::add_bytes`].
pub fn import_file(
    library: &mut Library,
    runner: &dyn CommandRunner,
    path: &Path,
    compress: bool,
    added_at: u64,
) -> Result<Entry, SaveError> {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or(SaveError::Unsupported)?;
    let prepared = prepare_file(library.dir(), runner, path, compress)?;
    let kind = prepared.format.kind();
    let id = library.unique_import_id(stem, kind);
    library
        .add_bytes(
            &id,
            &id,
            kind,
            0,
            0,
            Source::Import,
            added_at,
            prepared.compression_failed,
            &prepared.bytes,
        )
        .map_err(SaveError::from)
}

/// A file run through the import pipeline: its format, the bytes to store, and whether
/// compression ran but kept the original (see [`Entry::compression_failed`]).
#[derive(Debug)]
pub struct Prepared {
    pub format: Format,
    pub bytes: Vec<u8>,
    pub compression_failed: bool,
}

/// The import pipeline for one file, used by the import screen and the startup scan.
///
/// GIFs are kept as they are unless `compress` is set and the file is over [`MAX_GIF_BYTES`]
/// (see [`rewrites`]); WebP stays as it is; PNG/JPEG become a first-frame WebP at native size.
/// Temp files live in `dir`; nothing else is written.
pub fn prepare_file(
    dir: &Path,
    runner: &dyn CommandRunner,
    path: &Path,
    compress: bool,
) -> Result<Prepared, SaveError> {
    let bytes = fs::read(path).map_err(io_at(path))?;
    let format = sniff(&bytes).ok_or(SaveError::Unsupported)?;
    if format == Format::Gif && rewrites(format, bytes.len() as u64, compress) {
        return Ok(compress_or_original(dir, runner, &bytes)?);
    }
    let bytes = match format {
        Format::Png | Format::Jpeg => first_frame_bytes(dir, runner, &bytes)?,
        Format::Gif | Format::Webp => bytes,
    };
    Ok(Prepared {
        format,
        bytes,
        compression_failed: false,
    })
}

/// Whether the import pipeline rewrites a file of this format and size: a GIF over
/// [`MAX_GIF_BYTES`] when compressing, and every PNG/JPEG.
pub fn rewrites(format: Format, len: u64, compress: bool) -> bool {
    match format {
        Format::Gif => compress && len > MAX_GIF_BYTES,
        Format::Webp => false,
        Format::Png | Format::Jpeg => true,
    }
}

/// Whether a file the startup scan found needs the pipeline's rewrite (compression on) before
/// [`Library::adopt`]; such a file can call ImageMagick, so the app runs it off the UI thread.
pub fn needs_rewrite(path: &Path) -> bool {
    let len = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    detect_format(path).is_some_and(|format| rewrites(format, len, true))
}

/// Decodes a picture's first frame into a native-size WebP through ImageMagick. The output keeps
/// a `.webp` extension, or ImageMagick cannot infer the encoder.
fn first_frame_bytes(
    dir: &Path,
    runner: &dyn CommandRunner,
    original: &[u8],
) -> Result<Vec<u8>, SaveError> {
    let input = temp_path(dir, "first-frame-input.gif");
    let output = temp_path(dir, "first-frame.webp");
    fs::write(&input, original).map_err(io_at(&input))?;

    let encoded = first_frame_webp(runner, &input, &output)
        .map_err(SaveError::Imaging)
        .and_then(|()| Ok(fs::read(&output).map_err(io_at(&output))?));

    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&output);
    let bytes = encoded?;
    if bytes.is_empty() {
        return Err(SaveError::Imaging(ImagingError::EmptyOutput));
    }
    Ok(bytes)
}

/// Runs the compression passes on a GIF and keeps the smallest result that beats the original,
/// or the original with `compression_failed` set when none does.
fn compress_or_original(
    dir: &Path,
    runner: &dyn CommandRunner,
    original: &[u8],
) -> Result<Prepared, LibraryError> {
    let input = temp_path(dir, "gif");
    let output = temp_path(dir, "compressed.gif");
    std::fs::write(&input, original).map_err(io_at(&input))?;

    // Each pass reads the original, never the first-pass output, so nothing is quantised twice.
    let pass = |max_width, colors, fuzz, smaller_than: usize| {
        compress_gif(runner, &input, &output, max_width, colors, fuzz)
            .ok()
            .and_then(|()| std::fs::read(&output).ok())
            .filter(|bytes| !bytes.is_empty() && bytes.len() < smaller_than)
    };
    let mut best = pass(
        COMPRESS_MAX_WIDTH,
        COMPRESS_COLORS,
        COMPRESS_FUZZ,
        original.len(),
    );
    let best_len = best.as_ref().map_or(original.len(), Vec::len);
    if best_len as u64 > STRONG_COMPRESS_ABOVE_BYTES {
        best = pass(
            STRONG_COMPRESS_MAX_WIDTH,
            STRONG_COMPRESS_COLORS,
            STRONG_COMPRESS_FUZZ,
            best_len,
        )
        .or(best);
    }

    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);

    Ok(Prepared {
        format: Format::Gif,
        compression_failed: best.is_none(),
        bytes: best.unwrap_or_else(|| original.to_vec()),
    })
}

/// A unique temp path inside `dir`, for same-directory atomic writes and compression.
pub fn temp_path(dir: &Path, label: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(
        ".gif-search-{}.{unique}.{label}",
        std::process::id()
    ))
}

/// The label of a temp file that will be renamed to `path`: its name plus `.tmp`.
fn tmp_label(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or("media".into(), |name| name.to_string_lossy());
    format!("{name}.tmp")
}

/// Wraps an I/O failure on `path` for `map_err`.
fn io_at(path: &Path) -> impl FnOnce(io::Error) -> LibraryError + '_ {
    move |source| LibraryError::Io {
        path: path.to_path_buf(),
        source,
    }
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

/// Why a rename was refused or failed. Every variant renders as the reason the rename modal shows.
#[derive(Debug)]
pub enum RenameError {
    Blank,
    /// Another file of the same type already has the resulting file name.
    Taken(String),
    Library(LibraryError),
}

impl std::fmt::Display for RenameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenameError::Blank => write!(f, "The name cannot be blank."),
            RenameError::Taken(file) => write!(f, "{file} already exists."),
            RenameError::Library(error) => write!(f, "Could not rename: {error}"),
        }
    }
}

impl std::error::Error for RenameError {}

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
        fs::create_dir_all(&dir).map_err(io_at(&dir))?;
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

    /// Self-heals the manifest: drops entries whose file vanished, removes temp files another
    /// process left behind ([`stale_temp`]), and returns the media files copied into the
    /// directory by hand for [`Library::adopt`]. The order is oldest first (by mtime, equal mtimes
    /// by file name, last name first), so adopting them one by one at the front leaves the newest
    /// at the very front. Dot files and non-media files are ignored.
    pub fn scan(&mut self) -> Result<Vec<PathBuf>, LibraryError> {
        let paths: Vec<_> = std::fs::read_dir(&self.dir)
            .map_err(io_at(&self.dir))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        for path in &paths {
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(stale_temp)
            {
                let _ = fs::remove_file(path);
            }
        }
        let present: HashSet<&str> = paths
            .iter()
            .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
            .collect();

        let before = self.manifest.entries.len();
        self.manifest
            .entries
            .retain(|entry| present.contains(entry.file.as_str()));
        if self.manifest.entries.len() != before {
            self.save_manifest()?;
        }

        let known: HashSet<&str> = self
            .manifest
            .entries
            .iter()
            .map(|entry| entry.file.as_str())
            .collect();
        let mut fresh: Vec<(u64, String, PathBuf)> = paths
            .iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_str()?.to_string();
                if name == MANIFEST_NAME || name.starts_with('.') || known.contains(name.as_str()) {
                    return None;
                }
                detect_format(path)?;
                Some((modified_millis(path), name, path.clone()))
            })
            .collect();
        fresh.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        Ok(fresh.into_iter().map(|(_, _, path)| path).collect())
    }

    /// Registers a file [`Library::scan`] found, at the front, under its own name.
    ///
    /// With a pipeline result, the result replaces the file first. It is written in full to a
    /// temp file beside it and renamed into place, so a failure leaves the original intact. A GIF
    /// the pipeline kept is not rewritten, and its entry gets `compression_failed`. Without a
    /// result the file is registered as it is.
    ///
    /// A WebP under another extension (a converted PNG/JPEG) then moves to `<stem>.webp`, with a
    /// numeric suffix when that name is taken, so nothing is overwritten. A quit between the two
    /// steps leaves only that one WebP file, which the next scan finds and moves here.
    pub fn adopt(&mut self, path: &Path, prepared: Option<Prepared>) -> Result<Entry, SaveError> {
        let added_at = modified_millis(path);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(SaveError::Unsupported)?
            .to_string();

        let (kind, file, compression_failed) = match prepared {
            None => match detect_format(path) {
                Some(format @ (Format::Gif | Format::Webp)) => (format.kind(), name, false),
                _ => return Err(SaveError::Unsupported),
            },
            Some(Prepared {
                format,
                bytes,
                compression_failed,
            }) => {
                // The pipeline only ever returns smaller GIF bytes, so an equal length is the
                // original; a PNG/JPEG is always converted.
                let len = fs::metadata(path).map_err(io_at(path))?.len();
                if matches!(format, Format::Png | Format::Jpeg) || len != bytes.len() as u64 {
                    write_atomic(path, &bytes)?;
                }
                (format.kind(), name, compression_failed)
            }
        };
        let is_webp = |file: &str| {
            Path::new(file)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"))
        };
        let file = if kind == Kind::Webp && !is_webp(&file) {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or(SaveError::Unsupported)?;
            let target = self.unique_file(stem, Kind::Webp);
            fs::rename(path, self.dir.join(&target)).map_err(io_at(path))?;
            target
        } else {
            file
        };

        let stem = Path::new(&file)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(&file);
        let id = self.unique_import_id(stem, kind);
        let entry = Entry {
            id: id.clone(),
            title: id,
            file,
            kind,
            width: 0,
            height: 0,
            source: Source::Import,
            added_at,
            compression_failed,
        };
        self.manifest.insert_front(entry.clone());
        if let Err(error) = self.save_manifest() {
            // The file stays in place, so the next startup scan finds it again.
            self.manifest.remove(&entry.id, kind);
            return Err(SaveError::Library(error));
        }
        Ok(entry)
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
        compression_failed: bool,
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
            compression_failed,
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
    /// The reduced manifest is saved first, then the file is removed; if the removal
    /// fails the previous manifest is restored, so a failure leaves the entry, the
    /// file, and the manifest unchanged. A file that is already missing counts as
    /// deleted.
    pub fn delete(&mut self, id: &str, kind: Kind) -> Result<bool, LibraryError> {
        let Some(entry) = self.manifest.find(id, kind).cloned() else {
            return Ok(false);
        };
        let path = self.dir.join(&entry.file);
        let mut next = self.manifest.clone();
        next.remove(id, kind);
        next.save(&self.manifest_path())?;
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                // The bytes are still on disk; put the entry back so the next
                // startup does not treat them as an orphan. If the restore itself
                // fails, bytes are still safe and the scan will re-adopt the file.
                let _ = self.manifest.save(&self.manifest_path());
                return Err(LibraryError::Io { path, source });
            }
        }
        self.manifest = next;
        Ok(true)
    }

    /// Renames one variant: its title, and its file to `<name>.<ext>` through [`safe_stem`]. An
    /// imported item's id follows the new file stem; a Klipy item keeps its id so it is still
    /// recognised as saved. Recency order is unchanged; an unchanged name changes nothing.
    ///
    /// Another file is never overwritten. The file is renamed first, then the manifest is
    /// saved; if that save fails the file is renamed back and memory is left unchanged.
    pub fn rename(&mut self, id: &str, kind: Kind, name: &str) -> Result<Entry, RenameError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RenameError::Blank);
        }
        let Some(index) = self
            .manifest
            .entries
            .iter()
            .position(|entry| entry.id == id && entry.kind == kind)
        else {
            return Err(RenameError::Library(LibraryError::Io {
                path: self.dir.clone(),
                source: io::Error::new(io::ErrorKind::NotFound, format!("{id} is not saved")),
            }));
        };
        let old = self.manifest.entries[index].clone();
        if name == old.title {
            return Ok(old);
        }

        let stem = safe_stem(name);
        let file = format!("{stem}.{}", kind.extension());
        let new_id = match old.source {
            Source::Import => stem,
            Source::Remote => old.id.clone(),
        };
        let moves = file != old.file;
        let taken = self
            .manifest
            .entries
            .iter()
            .enumerate()
            .any(|(other, entry)| {
                other != index && entry.kind == kind && (entry.file == file || entry.id == new_id)
            });
        // On Windows the filesystem is case-insensitive: `Cat.gif` and `cat.gif` are
        // the same file, so a case-only rename of the same entry is allowed.
        let case_only = moves && cfg!(windows) && old.file.to_lowercase() == file.to_lowercase();
        if taken || (moves && !case_only && self.dir.join(&file).exists()) {
            return Err(RenameError::Taken(file));
        }

        let from = self.dir.join(&old.file);
        let to = self.dir.join(&file);
        if moves {
            // `hard_link` refuses an existing target, where `rename` would replace it.
            let failed = |source| {
                RenameError::Library(LibraryError::Io {
                    path: from.clone(),
                    source,
                })
            };
            if case_only {
                fs::rename(&from, &to).map_err(failed)?;
            } else {
                match fs::hard_link(&from, &to) {
                    Ok(()) => {
                        if let Err(source) = fs::remove_file(&from) {
                            let _ = fs::remove_file(&to);
                            return Err(failed(source));
                        }
                    }
                    Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
                        return Err(RenameError::Taken(file.clone()));
                    }
                    Err(_source) => {
                        // exFAT/FAT32 and most network shares have no hard links: fall
                        // back to a direct move instead of refusing every rename. The
                        // existence check above plus `Taken` mapping below keep the
                        // no-replace promise up to a check-then-rename race.
                        if self.dir.join(&file).exists() {
                            return Err(RenameError::Taken(file.clone()));
                        }
                        fs::rename(&from, &to).map_err(|rename_source| {
                            match rename_source.kind() {
                                io::ErrorKind::AlreadyExists => RenameError::Taken(file.clone()),
                                _ => failed(rename_source),
                            }
                        })?;
                    }
                }
            }
        }
        let mut next = self.manifest.clone();
        let entry = &mut next.entries[index];
        entry.id = new_id;
        entry.title = name.to_string();
        entry.file = file;
        let entry = entry.clone();
        if let Err(error) = next.save(&self.manifest_path()) {
            if moves {
                let _ = fs::rename(&to, &from);
            }
            return Err(RenameError::Library(error.into()));
        }
        self.manifest = next;
        Ok(entry)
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
/// Leading dots are dropped, so a name never becomes a hidden file the scan would ignore.
pub fn safe_stem(id: &str) -> String {
    let id = id.trim_start_matches('.');
    if id.is_empty() {
        return "media".to_string();
    }
    #[cfg(windows)]
    let id = id.trim_end_matches([' ', '.']);
    let mut safe = if !id.is_empty()
        && Path::new(id).file_name().and_then(|name| name.to_str()) == Some(id)
        && (!cfg!(windows) || !id.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c)))
    {
        id.to_owned()
    } else {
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
            "media".to_owned()
        } else {
            safe
        }
    };
    if cfg!(windows) {
        // Device names are reserved even with a file extension.
        let device = safe
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (device.starts_with("COM") || device.starts_with("LPT"))
                && matches!(
                    &device[3..],
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
        {
            safe.insert(0, '_');
        }
    }
    safe
}

/// Media formats identified from magic bytes alone (no `magick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gif,
    Webp,
    Png,
    Jpeg,
}

impl Format {
    /// The library variant the import pipeline stores this format as.
    pub fn kind(self) -> Kind {
        match self {
            Format::Gif => Kind::Gif,
            Format::Webp | Format::Png | Format::Jpeg => Kind::Webp,
        }
    }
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

fn detect_format(path: &Path) -> Option<Format> {
    let mut header = [0u8; 12];
    let mut file = fs::File::open(path).ok()?;
    let read = file.read(&mut header).ok()?;
    sniff(&header[..read])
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
    #[cfg(windows)]
    if matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(_))
    ) {
        let raw = raw.replace('\\', "/");
        if let Some(unc) = raw.strip_prefix("//?/UNC/").or_else(|| {
            (!raw.starts_with("//?/"))
                .then(|| raw.strip_prefix("//"))
                .flatten()
        }) {
            return format!("file://{}", utf8_percent_encode(unc, URL_SET));
        }
        let drive = raw.strip_prefix("//?/").unwrap_or(&raw);
        return format!("file:///{}", utf8_percent_encode(drive, URL_SET));
    }
    format!("file://{}", utf8_percent_encode(&raw, URL_SET))
}

/// Whether `name` is one of this app's temp files ([`temp_path`]) left by another process, i.e.
/// an earlier run that quit mid-write. The current process's own temps are in use.
fn stale_temp(name: &str) -> bool {
    name.strip_prefix(".gif-search-")
        .and_then(|rest| rest.split('.').next())
        .and_then(|pid| pid.parse::<u32>().ok())
        .is_some_and(|pid| pid != std::process::id())
}

/// Writes bytes through a temp file in the same directory, then renames into place.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), LibraryError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(io_at(path))?;
    }

    let temp = temp_path(path.parent().unwrap_or(Path::new("")), &tmp_label(path));

    let result = fs::write(&temp, bytes)
        .and_then(|()| fs::rename(&temp, path))
        .map_err(io_at(path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A stem is always one flat, visible, non-empty file name, and sanitising is stable.
        /// Known gaps, both refused by the OS with an error rather than losing data: a NUL byte
        /// passes through (no keyboard, Klipy id or file name can carry one), and nothing caps
        /// the length (a 300-character rename fails with "File name too long").
        #[test]
        fn safe_stems_are_flat_visible_and_stable(id in "\\PC{0,16}|[./\\\\ _-]{0,6}|[a.]{0,3}/[.]{0,3}") {
            let stem = safe_stem(&id);
            prop_assert!(!stem.is_empty());
            prop_assert!(!stem.starts_with('.'), "{stem:?}");
            prop_assert!(!stem.contains('/'), "{stem:?}");
            prop_assert_eq!(Path::new(&stem).file_name().and_then(|n| n.to_str()), Some(stem.as_str()));
            prop_assert_eq!(safe_stem(&stem), stem.clone(), "idempotent");
        }

        /// The startup scan deletes stale temps, so a user's own hidden file must never look like one.
        #[test]
        fn only_this_apps_temp_names_can_be_stale(
            name in "\\.[a-z.]{1,6}\\.[0-9]{1,6}\\.[0-9]{1,3}\\.tmp|\\.\\PC{0,20}|\\PC{0,20}",
        ) {
            prop_assume!(!name.starts_with(".gif-search-"));
            prop_assert!(!stale_temp(&name), "{name:?} would be deleted by the scan");
        }

        /// Every temp name this app writes ([`temp_path`], which `write_atomic` and the manifest
        /// use too) is stale exactly when another process wrote it.
        #[test]
        fn temp_names_are_stale_only_for_another_process(label in "[^/\\\\\\p{C}]{0,12}") {
            let me = std::process::id();
            let path = temp_path(Path::new("/library"), &label);
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            prop_assert!(!stale_temp(&name), "own temp {name:?} is in use");
            let foreign = name.replacen(&me.to_string(), &me.wrapping_add(1).to_string(), 1);
            prop_assert!(stale_temp(&foreign), "{foreign:?} is left by another process");
        }
    }
}
