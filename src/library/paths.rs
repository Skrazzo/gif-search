//! Library path expansion, validation and directory creation.
//!
//! The path comes from `library_path` in the config or, when absent, from
//! the platform’s per-user state directory.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// App directory name inside the per-user state directory.
pub const DEFAULT_NAME: &str = "gif-search";

/// Why a library path could not be used. Every variant names the offending value or path.
#[derive(Debug)]
pub enum LibraryPathError {
    Relative { value: String },
    NoHome,
    NotADirectory { path: PathBuf, value: String },
    Unwritable { path: PathBuf },
    Create { path: PathBuf, source: io::Error },
}

impl std::fmt::Display for LibraryPathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LibraryPathError::Relative { value } => write!(
                f,
                "library_path {value:?} must be an absolute path or start with ~ or $HOME"
            ),
            LibraryPathError::NoHome => {
                write!(
                    f,
                    "cannot resolve library_path: the user home directory is unavailable"
                )
            }
            LibraryPathError::NotADirectory { path, value } => write!(
                f,
                "library_path {value:?} points at {}, which is not a directory",
                path.display()
            ),
            LibraryPathError::Unwritable { path } => {
                write!(f, "library path {} is not writable", path.display())
            }
            LibraryPathError::Create { path, source } => {
                write!(
                    f,
                    "cannot create library directory {}: {source}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for LibraryPathError {}

/// Expands, normalises, validates and creates the library directory.
///
/// Accepts an absolute path or one starting with `~`/`$HOME`; relative values are refused so
/// the app never silently falls back to the default.
pub fn resolve(
    configured: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, LibraryPathError> {
    let path = match configured {
        Some(value) => expand(value, env)?,
        None => default_path(env)?,
    };
    let path = normalize(path);

    if !path.is_absolute() {
        return Err(LibraryPathError::Relative {
            value: configured.unwrap_or_default().to_string(),
        });
    }

    match fs::metadata(&path) {
        Ok(meta) if meta.is_dir() => {
            if !is_writable(&path) {
                return Err(LibraryPathError::Unwritable { path });
            }
        }
        Ok(_) => {
            return Err(LibraryPathError::NotADirectory {
                path: path.clone(),
                value: configured.unwrap_or_default().to_string(),
            });
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&path).map_err(|source| LibraryPathError::Create {
                path: path.clone(),
                source,
            })?;
        }
        Err(source) => {
            return Err(LibraryPathError::Create { path, source });
        }
    }

    Ok(path)
}

fn default_path(env: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, LibraryPathError> {
    if cfg!(windows) {
        if let Some(state) = env("LOCALAPPDATA").filter(|value| !value.is_empty()) {
            return Ok(PathBuf::from(state).join(DEFAULT_NAME).join("library"));
        }
        if let Some(profile) = env("USERPROFILE").filter(|value| !value.is_empty()) {
            return Ok(PathBuf::from(profile)
                .join("AppData")
                .join("Local")
                .join(DEFAULT_NAME)
                .join("library"));
        }
    }
    if let Some(state) = env("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(state).join(DEFAULT_NAME));
    }
    let home = if cfg!(windows) {
        // A MSYS `/c/...` HOME is not a Windows-absolute path; treat it as missing
        // here (USERPROFILE above already covered the normal case).
        env("HOME")
            .filter(|value| !value.is_empty())
            .filter(|value| PathBuf::from(value).is_absolute())
    } else {
        env("HOME").filter(|value| !value.is_empty())
    }
    .ok_or(LibraryPathError::NoHome)?;
    Ok(PathBuf::from(home)
        .join(".local")
        .join("state")
        .join(DEFAULT_NAME))
}

fn expand(value: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, LibraryPathError> {
    for prefix in ["~", "$HOME"] {
        let Some(rest) = value.strip_prefix(prefix) else {
            continue;
        };
        let relative = if rest.is_empty() {
            Some(rest)
        } else if cfg!(windows) {
            rest.strip_prefix(['/', '\\'])
        } else {
            rest.strip_prefix('/')
        };
        if let Some(relative) = relative {
            let home = if cfg!(windows) {
                // Git Bash/MSYS sets HOME to `/c/...`, which is root-relative but not
                // absolute on Windows; prefer a Windows-absolute home so `~/Gifs`
                // does not fail with "must be an absolute path".
                let absolute = |name: &str| {
                    env(name)
                        .filter(|home| !home.is_empty())
                        .filter(|home| PathBuf::from(home).is_absolute())
                };
                absolute("HOME")
                    .or_else(|| absolute("USERPROFILE"))
                    .or_else(|| env("HOME").filter(|home| !home.is_empty()))
                    .or_else(|| env("USERPROFILE").filter(|home| !home.is_empty()))
            } else {
                env("HOME").filter(|home| !home.is_empty())
            }
            .ok_or(LibraryPathError::NoHome)?;
            return Ok(PathBuf::from(home).join(relative));
        }
    }
    Ok(PathBuf::from(value))
}

/// Removes `.` components and resolves `..` lexically, without touching the filesystem.
fn normalize(path: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let was_normal = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if was_normal {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Creates and removes a probe file: mode bits alone miss whose bits apply, ACLs and read-only
/// mounts.
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    fs::File::create(&probe).is_ok() && fs::remove_file(&probe).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Lexical normalisation of an absolute path leaves no `.` or `..`, never climbs above
        /// the root, is idempotent, and `x/..` cancels.
        #[test]
        fn normalising_an_absolute_path_removes_every_dot_component(
            parts in prop::collection::vec(prop_oneof!["[a-c]{1,2}", Just(".".into()), Just("..".into())], 0..8),
            extra in "[a-c]{1,2}",
        ) {
            let root = if cfg!(windows) { "C:/" } else { "/" };
            let path: PathBuf = std::iter::once(root.to_string()).chain(parts).collect();
            let normal = normalize(path.clone());
            prop_assert!(normal.is_absolute());
            prop_assert!(
                normal.components().all(|c| matches!(c, Component::Prefix(_) | Component::RootDir | Component::Normal(_))),
                "{normal:?}"
            );
            prop_assert_eq!(normalize(normal.clone()), normal.clone());
            prop_assert_eq!(normalize(path.join(&extra).join("..")), normal);
        }
    }
}
