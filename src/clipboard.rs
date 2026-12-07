//! Clipboard file references through the platform's tool.
//!
//! Linux gets a `text/uri-list` payload on stdin (`wl-copy` on Wayland, `xclip`/`xsel` on X11);
//! macOS uses the pasteboard and Windows uses the native file-drop clipboard format.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::command::{CommandError, CommandRunner};
use crate::library::file_url;
use crate::requirements::{Os, Session, clipboard_hint};

/// How long a clipboard tool may take before the copy is reported as failed.
pub const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(5);

/// A clipboard failure that can be shown in the footer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardError {
    Missing { tool: String },
    Failed { tool: String, message: String },
}

impl std::fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipboardError::Missing { tool } => match clipboard_hint(tool) {
                Some(hint) => write!(f, "{tool} is not installed: {hint}"),
                None => write!(f, "{tool} is not installed"),
            },
            ClipboardError::Failed { tool, message } => write!(f, "{tool} failed: {message}"),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// Copies one media file as a file reference.
pub trait Clipboard {
    fn copy_file(&self, path: &Path) -> Result<(), ClipboardError>;
}

/// The Windows file-drop backend: copies one path, returning an error message on failure.
pub type WindowsCopy = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// The platform clipboard, spawning an injected runner.
pub struct SystemClipboard {
    os: Os,
    session: Session,
    runner: Arc<dyn CommandRunner + Send + Sync>,
    windows_copy: Option<WindowsCopy>,
}

impl SystemClipboard {
    pub fn new(os: Os, session: Session, runner: Arc<dyn CommandRunner + Send + Sync>) -> Self {
        Self {
            os,
            session,
            runner,
            windows_copy: None,
        }
    }

    /// Injects the Windows file-drop backend, so tests never touch the real clipboard.
    pub fn with_windows_copy(
        os: Os,
        session: Session,
        runner: Arc<dyn CommandRunner + Send + Sync>,
        copy: WindowsCopy,
    ) -> Self {
        Self {
            os,
            session,
            runner,
            windows_copy: Some(copy),
        }
    }

    fn run(&self, program: &str, args: &[&str], stdin: &[u8]) -> Result<(), ClipboardError> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        self.runner
            .run(program, &args, stdin, CLIPBOARD_TIMEOUT)
            .map_err(|error| match error {
                CommandError::NotFound { program } => ClipboardError::Missing { tool: program },
                other => ClipboardError::Failed {
                    tool: other.program().to_string(),
                    message: other.to_string(),
                },
            })
    }
}

impl Clipboard for SystemClipboard {
    fn copy_file(&self, path: &Path) -> Result<(), ClipboardError> {
        match self.os {
            Os::Windows => {
                let tool = "Windows clipboard".to_owned();
                if let Some(copy) = &self.windows_copy {
                    return copy(path).map_err(|message| ClipboardError::Failed { tool, message });
                }
                #[cfg(windows)]
                {
                    arboard::Clipboard::new()
                        .and_then(|mut clipboard| clipboard.set().file_list(&[path]))
                        .map_err(|error| ClipboardError::Failed {
                            tool,
                            message: error.to_string(),
                        })
                }
                #[cfg(not(windows))]
                {
                    Err(ClipboardError::Missing { tool })
                }
            }
            Os::MacOs => {
                let path = escape_applescript(&path.to_string_lossy());
                let script = format!("set the clipboard to (POSIX file \"{path}\")");
                self.run("osascript", &["-e", &script], b"")
            }
            Os::Linux => match self.session {
                Session::Wayland => {
                    let payload = uri_list(path);
                    self.run("wl-copy", &["--type", "text/uri-list"], payload.as_bytes())
                }
                Session::X11 => {
                    let payload = uri_list(path);
                    match self.run(
                        "xclip",
                        &["-selection", "clipboard", "-t", "text/uri-list", "-i"],
                        payload.as_bytes(),
                    ) {
                        Err(ClipboardError::Missing { .. }) => {
                            self.run("xsel", &["--clipboard", "--input"], payload.as_bytes())
                        }
                        result => result,
                    }
                }
            },
        }
    }
}

/// One newline-terminated `file://` URI, percent-encoded.
pub fn uri_list(path: &Path) -> String {
    format!("{}\n", file_url(path))
}

fn escape_applescript(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A clipboard that always reports a missing tool, for states built without a backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyClipboard;

impl Clipboard for EmptyClipboard {
    fn copy_file(&self, _path: &Path) -> Result<(), ClipboardError> {
        Err(ClipboardError::Missing {
            tool: "clipboard".to_string(),
        })
    }
}

/// A recorder for app tests.
#[derive(Default)]
pub struct FakeClipboard {
    pub calls: RefCell<Vec<PathBuf>>,
    pub error: RefCell<Option<ClipboardError>>,
}

impl FakeClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn failing(error: ClipboardError) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            error: RefCell::new(Some(error)),
        }
    }

    pub fn calls(&self) -> Vec<PathBuf> {
        self.calls.borrow().clone()
    }
}

impl Clipboard for FakeClipboard {
    fn copy_file(&self, path: &Path) -> Result<(), ClipboardError> {
        if let Some(error) = self.error.borrow().as_ref() {
            return Err(error.clone());
        }
        self.calls.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
}
