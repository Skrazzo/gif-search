//! Startup requirements: ImageMagick plus a platform clipboard tool.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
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
    /// The first executable `tool` on `PATH`, then (on macOS) the package-manager directories.
    /// Absolute or slash-containing paths are checked directly.
    pub fn find(&self, tool: &str) -> Option<PathBuf> {
        let tool = if self.os == Os::Windows && Path::new(tool).extension().is_none() {
            format!("{tool}.exe")
        } else {
            tool.to_owned()
        };
        let direct = Path::new(&tool);
        if direct.is_absolute()
            || tool.contains('/')
            || (self.os == Os::Windows && tool.contains('\\'))
        {
            return (self.is_executable)(direct).then(|| direct.to_path_buf());
        }
        let extra = if self.os == Os::MacOs {
            MACOS_TOOL_DIRS
        } else {
            &[]
        };
        self.path
            .iter()
            .map(PathBuf::as_path)
            .chain(extra.iter().map(|directory| Path::new(*directory)))
            .map(|directory| directory.join(&tool))
            .find(|candidate| (self.is_executable)(candidate))
    }

    /// Reads the real process environment.
    pub fn detect() -> Self {
        let os = if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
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

const WL_CLIPBOARD_HINT: &str =
    "install wl-clipboard (e.g. `pacman -S wl-clipboard` or `apt install wl-clipboard`)";
const XCLIP_HINT: &str = "install xclip or xsel (e.g. `pacman -S xclip` or `apt install xclip`)";

/// How to install a clipboard tool the app runs, by its program name.
pub fn clipboard_hint(tool: &str) -> Option<&'static str> {
    match tool {
        "wl-copy" => Some(WL_CLIPBOARD_HINT),
        "xclip" | "xsel" => Some(XCLIP_HINT),
        _ => None,
    }
}

/// Checks the hard startup requirements; every missing tool is reported in a stable order.
pub fn check(env: &Env) -> Result<(), Vec<MissingTool>> {
    let mut missing = Vec::new();

    if !has(env, "magick") {
        missing.push(MissingTool {
            name: "magick",
            hint: match env.os {
                Os::Windows => "install ImageMagick and add its installation directory to PATH",
                Os::MacOs => "install ImageMagick (e.g. `brew install imagemagick`)",
                Os::Linux => "install imagemagick (e.g. `pacman -S imagemagick` or `apt install imagemagick`)",
            },
        });
    }

    if env.os == Os::Linux {
        match env.session {
            Session::Wayland => {
                if !has(env, "wl-copy") {
                    missing.push(MissingTool {
                        name: "wl-copy",
                        hint: WL_CLIPBOARD_HINT,
                    });
                }
            }
            Session::X11 => {
                if !has(env, "xclip") && !has(env, "xsel") {
                    missing.push(MissingTool {
                        name: "xclip or xsel",
                        hint: XCLIP_HINT,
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

/// Package-manager bin directories a Finder-launched macOS app does not inherit in `PATH`.
const MACOS_TOOL_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];

/// Resolves `tool` against the real process environment. The same lookup backs the startup
/// check and `SystemRunner`, so detection and execution cannot disagree.
pub fn find_tool(tool: &str) -> Option<PathBuf> {
    Env::detect().find(tool)
}

fn has(env: &Env, tool: &str) -> bool {
    env.find(tool).is_some()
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
