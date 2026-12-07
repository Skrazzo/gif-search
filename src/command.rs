//! Spawning external tools (ImageMagick, clipboard helpers) behind an injectable runner.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static STDERR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A process failure, including a friendly NotFound case and a hard timeout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    NotFound {
        program: String,
    },
    Failed {
        program: String,
        status: i32,
        stderr: String,
    },
    Timeout {
        program: String,
        timeout: Duration,
    },
    Io {
        program: String,
        message: String,
    },
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommandError::NotFound { program } => write!(f, "{program} was not found on PATH"),
            CommandError::Failed {
                program,
                status,
                stderr,
            } => {
                let stderr = stderr.trim();
                if stderr.is_empty() {
                    write!(f, "{program} exited with status {status}")
                } else {
                    write!(f, "{program} exited with status {status}: {stderr}")
                }
            }
            CommandError::Timeout { program, timeout } => {
                write!(f, "{program} timed out after {timeout:?}")
            }
            CommandError::Io { program, message } => write!(f, "cannot run {program}: {message}"),
        }
    }
}

impl std::error::Error for CommandError {}

impl CommandError {
    pub fn program(&self) -> &str {
        match self {
            CommandError::NotFound { program }
            | CommandError::Failed { program, .. }
            | CommandError::Timeout { program, .. }
            | CommandError::Io { program, .. } => program,
        }
    }
}

/// The process boundary. Tests inject a recorder so no real tool ever runs.
pub trait CommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        stdin: &[u8],
        timeout: Duration,
    ) -> Result<(), CommandError>;
}

/// The real process runner.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        stdin: &[u8],
        timeout: Duration,
    ) -> Result<(), CommandError> {
        // Capture stderr through a real file, not a pipe: daemonising tools (wl-copy) fork and
        // keep inherited pipe descriptors open, which would make `wait_with_output` hang.
        let stderr_path = stderr_path();
        let stderr_file = File::create(&stderr_path).map_err(|error| CommandError::Io {
            program: program.to_string(),
            message: error.to_string(),
        })?;

        // Resolve like the startup check: a Finder-launched app's PATH omits Homebrew/MacPorts.
        let resolved = crate::requirements::find_tool(program);
        let executable = resolved.as_deref().unwrap_or_else(|| Path::new(program));
        let mut command = Command::new(executable);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;

            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match command
            .args(args)
            .stdin(if stdin.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr_file))
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                let _ = std::fs::remove_file(&stderr_path);
                return Err(if error.kind() == io::ErrorKind::NotFound {
                    CommandError::NotFound {
                        program: program.to_string(),
                    }
                } else {
                    CommandError::Io {
                        program: program.to_string(),
                        message: error.to_string(),
                    }
                });
            }
        };

        let result = (|| {
            if !stdin.is_empty()
                && let Some(mut pipe) = child.stdin.take()
            {
                pipe.write_all(stdin).map_err(|error| CommandError::Io {
                    program: program.to_string(),
                    message: error.to_string(),
                })?;
            }

            let status = wait_with_timeout(program, &mut child, timeout)?;
            let mut stderr = String::new();
            File::open(&stderr_path)
                .and_then(|mut file| file.read_to_string(&mut stderr))
                .ok();
            if status.success() {
                Ok(())
            } else {
                Err(CommandError::Failed {
                    program: program.to_string(),
                    status: status.code().unwrap_or(-1),
                    stderr,
                })
            }
        })();

        let _ = std::fs::remove_file(&stderr_path);
        result
    }
}

fn stderr_path() -> PathBuf {
    let unique = STDERR_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        ".gif-search-stderr-{}.{unique}",
        std::process::id()
    ))
}

fn wait_with_timeout(
    program: &str,
    child: &mut Child,
    timeout: Duration,
) -> Result<ExitStatus, CommandError> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CommandError::Timeout {
                        program: program.to_string(),
                        timeout,
                    });
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                return Err(CommandError::Io {
                    program: program.to_string(),
                    message: error.to_string(),
                });
            }
        }
    }
}
