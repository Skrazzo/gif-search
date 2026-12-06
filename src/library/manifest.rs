//! The on-disk manifest: recency order plus the metadata the grid needs.
//!
//! Writes are atomic (a temp file in the same directory, then rename) so a crash cannot
//! truncate a good manifest.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// File name inside the library directory.
pub const MANIFEST_NAME: &str = "manifest.json";
/// Current manifest schema version.
pub const VERSION: u32 = 1;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Which media variant an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Gif,
    Webp,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Gif => "gif",
            Kind::Webp => "webp",
        }
    }
}

/// Where the media came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Remote,
    Import,
}

/// One library item. `file` is always a flat file name inside the library directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub file: String,
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    pub source: Source,
    pub added_at: u64,
    /// Compression ran but no pass beat the original, so the original bytes were kept.
    /// Written only when true; older manifests without it load as false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compression_failed: bool,
}

/// The manifest. Vector order is recency, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub entries: Vec<Entry>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self::new()
    }
}

impl Manifest {
    pub fn new() -> Self {
        Self {
            version: VERSION,
            entries: Vec::new(),
        }
    }

    /// Loads a manifest. A missing file is an empty manifest; corrupt JSON is an error naming
    /// the path and leaves the file untouched.
    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::new()),
            Err(source) => {
                return Err(ManifestError::Read {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };

        serde_json::from_str(&text).map_err(|error| ManifestError::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), ManifestError> {
        self.save_with(path, |temp, bytes| fs::write(temp, bytes))
    }

    /// Saves through an injected writer, so tests can exercise a failed write without a real
    /// full disk. The temp file is removed on every failure path.
    pub fn save_with<F>(&self, path: &Path, writer: F) -> Result<(), ManifestError>
    where
        F: FnOnce(&Path, &[u8]) -> io::Result<()>,
    {
        let bytes = serde_json::to_vec_pretty(self).map_err(|error| ManifestError::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| ManifestError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }

        let temp = temp_path(path);
        let result = writer(&temp, &bytes)
            .map_err(|source| ManifestError::Write {
                path: path.to_path_buf(),
                source,
            })
            .and_then(|()| {
                fs::rename(&temp, path).map_err(|source| ManifestError::Write {
                    path: path.to_path_buf(),
                    source,
                })
            });

        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    pub fn find(&self, id: &str, kind: Kind) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.id == id && entry.kind == kind)
    }

    fn find_index(&self, id: &str, kind: Kind) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.id == id && entry.kind == kind)
    }

    /// Moves exactly one id/variant to the front, preserving the relative order of the rest.
    pub fn bump(&mut self, id: &str, kind: Kind) -> bool {
        let Some(index) = self.find_index(id, kind) else {
            return false;
        };
        let entry = self.entries.remove(index);
        self.entries.insert(0, entry);
        true
    }

    /// Removes and returns one variant.
    pub fn remove(&mut self, id: &str, kind: Kind) -> Option<Entry> {
        self.find_index(id, kind)
            .map(|index| self.entries.remove(index))
    }

    /// Puts a new entry at the front (newest first).
    pub fn insert_front(&mut self, entry: Entry) {
        self.entries.insert(0, entry);
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "manifest".to_string());
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{unique}.tmp", std::process::id()))
}

/// A manifest problem that must reach the user with the file path.
#[derive(Debug)]
pub enum ManifestError {
    Read { path: PathBuf, source: io::Error },
    Parse { path: PathBuf, message: String },
    Write { path: PathBuf, source: io::Error },
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::Read { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            ManifestError::Parse { path, message } => {
                write!(f, "{} is not valid JSON: {message}", path.display())
            }
            ManifestError::Write { path, source } => {
                write!(f, "cannot write {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ManifestError {}
