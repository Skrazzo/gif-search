//! Clipboard backends, URI payloads and failure mapping. No real tool is ever executed.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gif_search::clipboard::{Clipboard, ClipboardError, SystemClipboard, uri_list};
use gif_search::command::{CommandError, CommandRunner};
use gif_search::library::file_url;
use gif_search::requirements::{self, Os, Session};
use tempfile::TempDir;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    program: String,
    args: Vec<String>,
    stdin: Vec<u8>,
}

#[derive(Default)]
struct FakeRunner {
    calls: Mutex<Vec<Call>>,
    responses: Mutex<VecDeque<Result<(), CommandError>>>,
}

impl FakeRunner {
    fn with(responses: Vec<Result<(), CommandError>>) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into()),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        stdin: &[u8],
        _timeout: Duration,
    ) -> Result<(), CommandError> {
        self.calls.lock().unwrap().push(Call {
            program: program.to_string(),
            args: args.to_vec(),
            stdin: stdin.to_vec(),
        });
        self.responses.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
}

fn clipboard(os: Os, session: Session, runner: Arc<FakeRunner>) -> SystemClipboard {
    SystemClipboard::new(os, session, runner)
}

fn path_with_space(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("my gif.gif")
}

#[test]
fn a_path_with_a_space_becomes_one_percent_encoded_file_uri_and_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_with_space(&dir);
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner.clone());

    clipboard.copy_file(&path).unwrap();

    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    let expected = format!("{}\n", file_url(&path));
    assert_eq!(String::from_utf8(calls[0].stdin.clone()).unwrap(), expected);
    assert!(calls[0].stdin.ends_with(b"\n"));
    assert!(!calls[0].stdin[..calls[0].stdin.len() - 1].contains(&b'\n'));
}

#[test]
fn reserved_filename_characters_cannot_inject_arguments_or_a_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad #?&;$ \" ' \nname.gif");
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner.clone());

    clipboard.copy_file(&path).unwrap();

    let call = &runner.calls()[0];
    assert_eq!(call.program, "wl-copy");
    assert_eq!(call.args, ["--type", "text/uri-list"]);
    assert_eq!(call.stdin.iter().filter(|byte| **byte == b'\n').count(), 1);
    assert_eq!(
        String::from_utf8(call.stdin.clone()).unwrap(),
        uri_list(&path)
    );
}

#[test]
fn a_wayland_session_uses_wl_copy_with_the_uri_list_type() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner.clone());

    clipboard.copy_file(&path_with_space(&dir)).unwrap();

    let call = &runner.calls()[0];
    assert_eq!(call.program, "wl-copy");
    assert_eq!(call.args, ["--type", "text/uri-list"]);
}

#[test]
fn an_x11_session_uses_xclip_with_the_uri_list_type() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::Linux, Session::X11, runner.clone());

    clipboard.copy_file(&path_with_space(&dir)).unwrap();

    let call = &runner.calls()[0];
    assert_eq!(call.program, "xclip");
    assert_eq!(
        call.args,
        ["-selection", "clipboard", "-t", "text/uri-list", "-i"]
    );
}

#[test]
fn an_x11_session_falls_back_to_xsel_when_xclip_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::with(vec![Err(CommandError::NotFound {
        program: "xclip".to_string(),
    })]));
    let clipboard = clipboard(Os::Linux, Session::X11, runner.clone());

    clipboard.copy_file(&path_with_space(&dir)).unwrap();

    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].program, "xsel");
    assert_eq!(calls[1].args, ["--clipboard", "--input"]);
}

#[test]
fn macos_uses_osascript_with_a_posix_file() {
    let path = Path::new("/tmp/my gif.gif");
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::MacOs, Session::Wayland, runner.clone());

    clipboard.copy_file(path).unwrap();

    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "osascript");
    let script = calls[0].args.join(" ");
    assert!(script.contains("POSIX file"), "{script}");
    assert!(
        script.contains(&path.to_string_lossy().to_string()),
        "{script}"
    );
}

#[test]
fn macos_escapes_quotes_and_backslashes_in_the_path() {
    let path = Path::new("/tmp/a \"quoted\" \\ name.gif");
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::MacOs, Session::Wayland, runner.clone());

    clipboard.copy_file(path).unwrap();

    assert_eq!(
        runner.calls()[0].args,
        [
            "-e",
            "set the clipboard to (POSIX file \"/tmp/a \\\"quoted\\\" \\\\ name.gif\")"
        ]
    );
}

#[test]
fn an_x11_failure_other_than_not_found_does_not_fall_back_to_xsel() {
    let runner = Arc::new(FakeRunner::with(vec![Err(CommandError::Failed {
        program: "xclip".to_string(),
        status: 1,
        stderr: "cannot open display".to_string(),
    })]));
    let clipboard = clipboard(Os::Linux, Session::X11, runner.clone());

    let error = clipboard.copy_file(Path::new("/tmp/a.gif")).unwrap_err();

    assert!(matches!(error, ClipboardError::Failed { .. }), "{error:?}");
    let calls = runner.calls();
    assert_eq!(calls.len(), 1, "xsel must not run after a failed xclip");
    assert_eq!(calls[0].program, "xclip");
}

#[test]
fn a_missing_tool_is_an_error_naming_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::with(vec![Err(CommandError::NotFound {
        program: "wl-copy".to_string(),
    })]));
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner);

    let error = clipboard.copy_file(&path_with_space(&dir)).unwrap_err();

    assert_eq!(
        error,
        ClipboardError::Missing {
            tool: "wl-copy".to_string()
        }
    );
    assert!(error.to_string().contains("wl-copy"));
}

#[test]
fn a_missing_clipboard_tool_says_how_to_install_it_like_the_startup_check() {
    for (session, tools) in [
        (Session::Wayland, &["wl-copy"][..]),
        (Session::X11, &["xclip", "xsel"][..]),
    ] {
        let env = requirements::Env {
            os: Os::Linux,
            session,
            path: vec!["/usr/bin".into()],
            is_executable: Box::new(|path| path.ends_with("magick")),
        };
        let hint = requirements::check(&env).unwrap_err()[0].hint;
        let not_found = tools
            .iter()
            .map(|tool| {
                Err(CommandError::NotFound {
                    program: tool.to_string(),
                })
            })
            .collect();
        let runner = Arc::new(FakeRunner::with(not_found));

        let error = clipboard(Os::Linux, session, runner)
            .copy_file(Path::new("/tmp/a.gif"))
            .unwrap_err();

        assert!(error.to_string().contains(hint), "{session:?}: {error}");
    }
}

#[test]
fn a_non_zero_exit_carries_the_tools_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(FakeRunner::with(vec![Err(CommandError::Failed {
        program: "wl-copy".to_string(),
        status: 1,
        stderr: "cannot connect to display".to_string(),
    })]));
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner);

    let error = clipboard.copy_file(&path_with_space(&dir)).unwrap_err();

    assert!(error.to_string().contains("cannot connect to display"));
    assert!(
        error.to_string().contains("wl-copy"),
        "the message names the tool: {error}"
    );
}

#[test]
fn a_failure_never_panics() {
    let runner = Arc::new(FakeRunner::with(vec![Err(CommandError::Io {
        program: "wl-copy".to_string(),
        message: "broken pipe".to_string(),
    })]));
    let clipboard = clipboard(Os::Linux, Session::Wayland, runner);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        clipboard.copy_file(Path::new("x.gif"))
    }));

    assert!(result.is_ok());
    assert!(result.unwrap().is_err());
}

#[cfg(not(windows))]
#[test]
fn windows_without_a_backend_reports_a_missing_tool() {
    let runner = Arc::new(FakeRunner::default());
    let clipboard = clipboard(Os::Windows, Session::Wayland, runner);

    let error = clipboard.copy_file(Path::new("/tmp/a.gif")).unwrap_err();

    assert_eq!(
        error,
        ClipboardError::Missing {
            tool: "Windows clipboard".to_string()
        }
    );
}

#[test]
fn windows_copies_through_the_injected_file_list_backend() {
    use std::sync::Mutex;

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    let runner = Arc::new(FakeRunner::default());
    let clipboard = SystemClipboard::with_windows_copy(
        Os::Windows,
        Session::Wayland,
        runner,
        Arc::new(move |path: &Path| {
            seen_clone.lock().unwrap().push(path.to_path_buf());
            Ok(())
        }),
    );

    let path = Path::new("/tmp/my gif.gif");
    clipboard.copy_file(path).unwrap();

    assert_eq!(*seen.lock().unwrap(), vec![path.to_path_buf()]);
}

#[test]
fn a_windows_backend_failure_names_the_tool() {
    let runner = Arc::new(FakeRunner::default());
    let clipboard = SystemClipboard::with_windows_copy(
        Os::Windows,
        Session::Wayland,
        runner,
        Arc::new(|_: &Path| Err("locked".to_string())),
    );

    let error = clipboard.copy_file(Path::new("/tmp/a.gif")).unwrap_err();

    assert!(matches!(error, ClipboardError::Failed { .. }), "{error:?}");
    assert!(error.to_string().contains("Windows clipboard"), "{error}");
    assert!(error.to_string().contains("locked"), "{error}");
}
