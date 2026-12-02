//! Startup requirements: ImageMagick plus a platform clipboard tool.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Wayland,
    X11,
}

/// The machine facts the check depends on, injected so tests never touch the real system.
pub struct Env {
    pub os: Os,
    pub session: Session,
    pub path: Vec<PathBuf>,
    pub is_executable: Box<dyn Fn(&Path) -> bool>,
}

/// A required tool that is absent or not executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingTool {
    pub name: &'static str,
    pub hint: &'static str,
}

impl Env {
    /// Reads the real process environment.
    pub fn detect() -> Self {
        let os = if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        };
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE")
                .map(|kind| kind.eq_ignore_ascii_case("wayland"))
                .unwrap_or(false);
        let session = if wayland {
            Session::Wayland
        } else {
            Session::X11
        };
        let path = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();

        Self {
            os,
            session,
            path,
            is_executable: Box::new(is_executable),
        }
    }
}

/// Checks the hard startup requirements; every missing tool is reported in a stable order.
pub fn check(env: &Env) -> Result<(), Vec<MissingTool>> {
    let mut missing = Vec::new();

    if !has(env, "magick") {
        missing.push(MissingTool {
            name: "magick",
            hint: "install imagemagick (e.g. `pacman -S imagemagick` or `apt install imagemagick`)",
        });
    }

    if env.os == Os::Linux {
        match env.session {
            Session::Wayland => {
                if !has(env, "wl-copy") {
                    missing.push(MissingTool {
                        name: "wl-copy",
                        hint: "install wl-clipboard (e.g. `pacman -S wl-clipboard` or `apt install wl-clipboard`)",
                    });
                }
            }
            Session::X11 => {
                if !has(env, "xclip") && !has(env, "xsel") {
                    missing.push(MissingTool {
                        name: "xclip or xsel",
                        hint: "install xclip or xsel (e.g. `pacman -S xclip` or `apt install xclip`)",
                    });
                }
            }
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

fn has(env: &Env, tool: &str) -> bool {
    env.path
        .iter()
        .any(|directory| (env.is_executable)(&directory.join(tool)))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}
