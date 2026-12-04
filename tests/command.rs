//! The real process runner: stderr capture, stdin, timeout and cleanup.

#![cfg(unix)]

use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gif_search::command::{CommandError, CommandRunner, SystemRunner};

/// The runner writes a per-process stderr temp file; serialise so cleanup checks are exact.
static RUNNER_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    RUNNER_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn stderr_files() -> Vec<String> {
    let prefix = format!(".gif-search-stderr-{}.", std::process::id());
    fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&prefix))
        .collect()
}

#[test]
fn stderr_is_captured_for_a_failed_command() {
    let _guard = lock();

    let error = SystemRunner
        .run(
            "sh",
            &["-c".to_string(), "echo boom >&2; exit 3".to_string()],
            b"",
            Duration::from_secs(5),
        )
        .unwrap_err();

    match error {
        CommandError::Failed {
            program,
            status,
            stderr,
        } => {
            assert_eq!(program, "sh");
            assert_eq!(status, 3);
            assert!(stderr.contains("boom"), "{stderr}");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_forked_background_child_does_not_hold_the_runner_open() {
    let _guard = lock();
    let started = Instant::now();
    SystemRunner
        .run(
            "sh",
            &["-c".to_string(), "sleep 2 &".to_string()],
            b"",
            Duration::from_secs(5),
        )
        .unwrap();

    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the runner waited for the forked child: {:?}",
        started.elapsed()
    );
}

#[test]
fn a_missing_program_is_reported_as_not_found() {
    let _guard = lock();

    let error = SystemRunner
        .run(
            "gif-search-definitely-not-a-program",
            &[],
            b"",
            Duration::from_secs(5),
        )
        .unwrap_err();

    assert!(
        matches!(error, CommandError::NotFound { .. }),
        "X11 fallback and the copy message rely on NotFound: {error:?}"
    );
}

#[test]
fn stdin_is_written_to_the_process() {
    let _guard = lock();
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("stdin.txt");
    let script = format!("cat > \"{}\"", output.display());

    SystemRunner
        .run(
            "sh",
            &["-c".to_string(), script],
            b"uri-list payload\n",
            Duration::from_secs(5),
        )
        .unwrap();

    assert_eq!(fs::read(&output).unwrap(), b"uri-list payload\n");
}

#[test]
fn a_hung_process_times_out_and_is_killed() {
    let _guard = lock();
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("finished");
    let script = format!("sleep 0.5; echo done > {}", marker.display());
    let started = Instant::now();

    let error = SystemRunner
        .run(
            "sh",
            &["-c".to_string(), script],
            b"",
            Duration::from_millis(50),
        )
        .unwrap_err();

    assert!(matches!(error, CommandError::Timeout { .. }), "{error:?}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the runner did not return promptly: {:?}",
        started.elapsed()
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(!marker.exists(), "the timed-out child kept running");
}

#[test]
fn no_stderr_temp_file_is_left_behind() {
    let _guard = lock();
    let before = stderr_files();

    SystemRunner
        .run(
            "sh",
            &["-c".to_string(), "printf ok".to_string()],
            b"",
            Duration::from_secs(5),
        )
        .unwrap();

    let after = stderr_files();
    assert_eq!(after, before, "stderr temp files are cleaned up");
}
