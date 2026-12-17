//! Typed, supervised invocations of trusted guest tools.
//!
//! The UI never supplies a program, shell fragment or arbitrary environment.
//! Callers build one [`CommandSpec`] from a compiled action and pass arguments
//! separately. Output tails are bounded and a deadline kills the child.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

const STDERR_TAIL: usize = 16 * 1024;
const STDOUT_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerAction {
    Capability,
    Inspect,
    Resolve,
    Fetch,
    Install,
    Query,
    ListEntries,
    Launch,
    RemoveOwned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Podman,
    Gpgv,
    Openssl,
}

impl Program {
    pub(crate) fn executable(self) -> PathBuf {
        match self {
            Self::Podman => {
                #[cfg(debug_assertions)]
                if let Some(path) = std::env::var_os("AIO_GUEST_PODMAN") {
                    return PathBuf::from(path);
                }
                PathBuf::from("podman")
            }
            Self::Gpgv => {
                #[cfg(debug_assertions)]
                if let Some(path) = std::env::var_os("AIO_GUEST_GPGV") {
                    return PathBuf::from(path);
                }
                PathBuf::from("gpgv")
            }
            Self::Openssl => {
                #[cfg(debug_assertions)]
                if let Some(path) = std::env::var_os("AIO_GUEST_OPENSSL") {
                    return PathBuf::from(path);
                }
                PathBuf::from("openssl")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub action: RunnerAction,
    pub program: Program,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
    /// Test/lab override for the trusted program path. Never set from page input.
    pub executable: Option<PathBuf>,
}

impl CommandSpec {
    #[must_use]
    pub fn new(action: RunnerAction, program: Program) -> Self {
        Self {
            action,
            program,
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            timeout: Duration::from_secs(30),
            executable: None,
        }
    }

    #[must_use]
    pub fn args(mut self, args: impl IntoIterator<Item = String>) -> Self {
        self.args = args.into_iter().collect();
        self
    }

    #[must_use]
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum RunnerError {
    #[error("the trusted tool could not start: {0}")]
    Spawn(String),
    #[error("the trusted tool exceeded its deadline")]
    Timeout,
    #[error("the trusted tool returned no exit status")]
    NoStatus,
}

/// Run one typed command with a clean environment and bounded output.
pub async fn run(spec: &CommandSpec) -> Result<RunnerOutput, RunnerError> {
    Box::pin(run_with_log(spec, None)).await
}

/// Run a command while appending its raw stdout/stderr to a live log file.
pub async fn run_with_log(spec: &CommandSpec, log_path: Option<&Path>) -> Result<RunnerOutput, RunnerError> {
    let executable = spec.executable.clone().unwrap_or_else(|| spec.program.executable());
    let mut command = Command::new(executable);
    command
        .args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env_clear();
    if let Some(cwd) = &spec.cwd {
        command.current_dir(cwd);
    }
    for (key, value) in &spec.env {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(|error| RunnerError::Spawn(error.to_string()))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let log = log_path.map(Path::to_path_buf);
    let output = tokio::time::timeout(spec.timeout, async {
        let (stdout, stderr, status) = tokio::join!(
            read_stream(stdout, log.clone(), STDOUT_LIMIT),
            read_stream(stderr, log, STDERR_TAIL),
            child.wait(),
        );
        (stdout, stderr, status)
    })
    .await;
    let (stdout, stderr, status) = match output {
        Ok((stdout, stderr, Ok(status))) => (stdout, stderr, status),
        Ok((_, _, Err(error))) => return Err(RunnerError::Spawn(error.to_string())),
        Err(_) => return Err(RunnerError::Timeout),
    };
    Ok(RunnerOutput {
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

async fn read_stream<R: AsyncRead + Unpin>(reader: Option<R>, log: Option<PathBuf>, limit: usize) -> Vec<u8> {
    let Some(mut reader) = reader else {
        return Vec::new();
    };
    let mut file = match log {
        Some(path) => tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .ok(),
        None => None,
    };
    let mut buffer = [0_u8; 8192];
    let mut tail = Vec::new();
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                if let Some(file) = &mut file {
                    let _ = file.write_all(&buffer[..count]).await;
                    let _ = file.flush().await;
                }
                if count >= limit {
                    tail.clear();
                    tail.extend_from_slice(&buffer[count - limit..]);
                } else {
                    tail.extend_from_slice(&buffer[..count]);
                    if tail.len() > limit {
                        let excess = tail.len() - limit;
                        tail.drain(..excess);
                    }
                }
            }
        }
    }
    tail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_command_has_a_clean_environment_and_bounded_tail() {
        let script = std::env::temp_dir().join(format!("aio-runner-{}", crate::services::library::generate_key()));
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf '%s' \"$AIO_SECRET\"\nprintf 'error-tail' >&2\nprintf 'done' >&2\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let mut spec = CommandSpec::new(RunnerAction::Capability, Program::Podman);
        spec.args = vec![];
        spec.timeout = Duration::from_secs(5);
        spec.executable = Some(script.clone());
        let output = run(&spec).await.unwrap();
        assert_eq!(output.stdout, "");
        assert_eq!(output.stderr, "error-taildone");
        let _ = std::fs::remove_file(script);
    }
}
