//! Native host package-manager planning and application for matching formats.
//!
//! Native installs use the host's own package manager and repositories. Only
//! the package manager is trusted; the manager never edits repository configs.

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

pub const PROVIDER_NATIVE: &str = "native";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostManager {
    Apt { codename: String },
    Dnf5 { release: String },
    Pacman,
}

impl HostManager {
    #[must_use]
    pub fn id(&self) -> &'static str {
        match self {
            Self::Apt { .. } => "apt",
            Self::Dnf5 { .. } => "dnf5",
            Self::Pacman => "pacman",
        }
    }

    #[must_use]
    pub fn profile(&self) -> String {
        format!("host-{}", self.id())
    }

    #[must_use]
    pub fn arch(&self) -> &'static str {
        match self {
            Self::Apt { .. } => "amd64",
            Self::Dnf5 { .. } | Self::Pacman => "x86_64",
        }
    }

    #[must_use]
    pub fn accepts_arch(&self, arch: &str) -> bool {
        matches!(arch, "all" | "noarch" | "any") || arch == self.arch()
    }

    #[must_use]
    pub fn target_id(&self) -> String {
        match self {
            Self::Apt { codename } => format!("host:apt:{codename}:amd64"),
            Self::Dnf5 { release } => format!("host:dnf5:{release}:x86_64"),
            Self::Pacman => "host:pacman:rolling:x86_64".to_owned(),
        }
    }

    #[must_use]
    pub fn runtime_reference(&self) -> String {
        match self {
            Self::Apt { .. } => "Host APT package manager".to_owned(),
            Self::Dnf5 { .. } => "Host DNF5 package manager".to_owned(),
            Self::Pacman => "Host pacman package manager".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativePackage {
    pub version: String,
    pub arch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeEntry {
    pub entry_id: String,
    pub executable: Vec<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeError {
    pub code: &'static str,
    pub message: String,
}

impl NativeError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativePlan {
    pub resolved: Vec<String>,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub warnings: Vec<String>,
}

#[must_use]
pub fn parse_os_release(content: &str) -> Option<HostManager> {
    let mut id = String::new();
    let mut like = String::new();
    let mut codename = String::new();
    let mut version = String::new();
    for line in content.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'').to_owned();
        match key.trim() {
            "ID" => id = value.to_ascii_lowercase(),
            "ID_LIKE" => like = value.to_ascii_lowercase(),
            "VERSION_CODENAME" | "UBUNTU_CODENAME" => {
                if codename.is_empty() {
                    codename = value;
                }
            }
            "VERSION_ID" => version = value,
            _ => {}
        }
    }
    let tokens: Vec<&str> = std::iter::once(id.as_str()).chain(like.split_whitespace()).collect();
    if tokens
        .iter()
        .any(|token| matches!(*token, "debian" | "ubuntu" | "linuxmint" | "pop" | "pikaos" | "pika"))
    {
        return Some(HostManager::Apt {
            codename: if codename.is_empty() {
                "host".to_owned()
            } else {
                codename
            },
        });
    }
    if tokens
        .iter()
        .any(|token| matches!(*token, "fedora" | "rhel" | "centos" | "rocky" | "almalinux"))
    {
        return Some(HostManager::Dnf5 {
            release: if version.is_empty() { "host".to_owned() } else { version },
        });
    }
    if tokens
        .iter()
        .any(|token| matches!(*token, "arch" | "archlinux" | "manjaro" | "endeavouros"))
    {
        return Some(HostManager::Pacman);
    }
    None
}

#[must_use]
/// Where a host path really is. Debug builds can redirect it to a test folder.
pub fn host_path(path: &str) -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("AIO_HOST_ROOT") {
        return PathBuf::from(root).join(path.trim_start_matches('/'));
    }
    PathBuf::from(path)
}

pub fn detect() -> Option<HostManager> {
    let content = std::fs::read_to_string(host_path("/etc/os-release")).ok()?;
    let manager = parse_os_release(&content)?;
    let present = |path: &str| host_path(path).is_file();
    let available = match manager {
        HostManager::Apt { .. } => present("/usr/bin/apt-get") && present("/usr/bin/dpkg-query"),
        HostManager::Dnf5 { .. } => present("/usr/bin/dnf5") && present("/usr/bin/rpm"),
        HostManager::Pacman => present("/usr/bin/pacman"),
    };
    available.then_some(manager)
}

fn output_tail(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(stdout));
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(stderr));
    let trimmed = text.trim();
    let start = trimmed.len().saturating_sub(400);
    trimmed[start..].replace(char::is_control, " ")
}

fn command(program: &str, args: &[String]) -> Command {
    let mut command = Command::new(host_path(program));
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn run(program: &str, args: &[String], timeout: Duration) -> Result<(i32, Vec<u8>, Vec<u8>), NativeError> {
    let future = command(program, args).output();
    let output = tokio::time::timeout(timeout, future)
        .await
        .map_err(|_| NativeError::new("host_timeout", "the host package manager did not finish in time"))?
        .map_err(|error| NativeError::new("host_unavailable", error.to_string()))?;
    Ok((output.status.code().unwrap_or(-1), output.stdout, output.stderr))
}

fn read_tail_bytes(path: &Path) -> Vec<u8> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let start = bytes.len().saturating_sub(64 * 1024);
    bytes[start..].to_vec()
}

async fn run_to_files(
    program: &str,
    args: &[String],
    timeout: Duration,
    log_path: Option<&Path>,
) -> Result<(i32, Vec<u8>, Vec<u8>), NativeError> {
    let temp_paths = if log_path.is_none() {
        let stamp = crate::services::library::generate_key();
        Some((
            std::env::temp_dir().join(format!("aio-host-{stamp}.out")),
            std::env::temp_dir().join(format!("aio-host-{stamp}.err")),
        ))
    } else {
        None
    };
    let (stdout_path, stderr_path, shared) = match log_path {
        Some(path) => (path.to_path_buf(), path.to_path_buf(), true),
        None => {
            let (out, err) = temp_paths.as_ref().unwrap();
            (out.clone(), err.clone(), false)
        }
    };
    let open = |path: &Path| {
        let mut options = OpenOptions::new();
        if shared {
            options.create(true).append(true);
        } else {
            options.write(true).create_new(true);
        }
        options
            .mode(0o600)
            .open(path)
            .map_err(|error| NativeError::new("storage_failed", error.to_string()))
    };
    let stdout_file = open(&stdout_path)?;
    let stderr_file = if shared {
        stdout_file
            .try_clone()
            .map_err(|error| NativeError::new("storage_failed", error.to_string()))?
    } else {
        open(&stderr_path)?
    };
    let mut cmd = command(program, args);
    cmd.stdout(Stdio::from(stdout_file)).stderr(Stdio::from(stderr_file));
    let mut child = cmd
        .spawn()
        .map_err(|error| NativeError::new("host_unavailable", error.to_string()))?;
    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => {
            if !shared {
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
            }
            return Err(NativeError::new("host_unavailable", error.to_string()));
        }
        Err(_) => {
            let _ = child.kill().await;
            if !shared {
                let _ = std::fs::remove_file(&stdout_path);
                let _ = std::fs::remove_file(&stderr_path);
            }
            return Err(NativeError::new(
                "host_timeout",
                "the host package manager did not finish in time",
            ));
        }
    };
    let stdout = read_tail_bytes(&stdout_path);
    let stderr = if shared {
        Vec::new()
    } else {
        read_tail_bytes(&stderr_path)
    };
    if !shared {
        let _ = std::fs::remove_file(&stdout_path);
        let _ = std::fs::remove_file(&stderr_path);
    }
    Ok((status.code().unwrap_or(-1), stdout, stderr))
}

fn privileged_arguments(
    program: &str,
    envs: &[String],
    args: &[String],
    authorized_marker: Option<&Path>,
) -> Vec<String> {
    let mut command = vec!["/usr/bin/env".to_owned()];
    command.extend(envs.iter().cloned());
    command.push(program.to_owned());
    command.extend(args.iter().cloned());
    match authorized_marker {
        Some(marker) => {
            let mut wrapped = vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "touch -- \"$1\" || exit 1; shift; exec \"$@\"".to_owned(),
                "aio-auth".to_owned(),
                marker.display().to_string(),
            ];
            wrapped.extend(command);
            wrapped
        }
        None => command,
    }
}

async fn run_privileged(
    program: &str,
    args: &[String],
    timeout: Duration,
    authorized_marker: Option<&Path>,
    log_path: Option<&Path>,
) -> Result<(), NativeError> {
    // Tests run the fake tool directly, so they never ask for a password.
    #[cfg(debug_assertions)]
    if std::env::var_os("AIO_HOST_ROOT").is_some() {
        if let Some(marker) = authorized_marker {
            let _ = std::fs::write(marker, b"");
        }
        let (code, stdout, stderr) = run_to_files(program, args, timeout, log_path).await?;
        if code == 0 {
            return Ok(());
        }
        return Err(NativeError::new("host_install_failed", output_tail(&stdout, &stderr)));
    }
    let mut envs = vec![
        "LC_ALL=C".to_owned(),
        "LANG=C".to_owned(),
        "DEBIAN_FRONTEND=noninteractive".to_owned(),
    ];
    envs.extend(std::env::vars().filter_map(|(key, value)| {
        matches!(
            key.as_str(),
            "PATH" | "HOME" | "USER" | "LOGNAME" | "XDG_RUNTIME_DIR" | "DBUS_SESSION_BUS_ADDRESS"
        )
        .then(|| format!("{key}={value}"))
    }));
    let pkexec = Path::new("/usr/bin/pkexec");
    let sudo = Path::new("/usr/bin/sudo");
    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    if pkexec.is_file() {
        candidates.push((
            "/usr/bin/pkexec".to_owned(),
            privileged_arguments(program, &envs, args, authorized_marker),
        ));
    }
    if sudo.is_file() {
        let mut full = vec!["-n".to_owned()];
        full.extend(privileged_arguments(program, &envs, args, authorized_marker));
        candidates.push(("/usr/bin/sudo".to_owned(), full));
    }
    if candidates.is_empty() {
        return Err(NativeError::new(
            "authentication_unavailable",
            "neither pkexec nor sudo is available to authorize a host package change",
        ));
    }
    let mut last = None;
    for (wrapper, full) in candidates {
        let (code, stdout, stderr) = run_to_files(&wrapper, &full, timeout, log_path).await?;
        if code == 0 {
            return Ok(());
        }
        let tail = output_tail(&stdout, &stderr);
        last = Some((code, tail));
        if wrapper.ends_with("pkexec") {
            // 126/127 mean the authorization dialog was dismissed or pkexec is unusable.
            if matches!(code, 126 | 127) {
                return Err(NativeError::new(
                    "authentication_cancelled",
                    "host administrator authorization was not granted",
                ));
            }
        }
    }
    let (code, tail) = last.unwrap_or((1, String::new()));
    Err(NativeError::new(
        "host_install_failed",
        format!("the host package manager failed (exit {code}): {tail}"),
    ))
}

fn parse_size(text: &str, unit: &str) -> Option<u64> {
    let value: f64 = text.replace(',', "").parse().ok()?;
    let factor = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1000.0,
        "MB" => 1_000_000.0,
        "GB" => 1_000_000_000.0,
        _ => return None,
    };
    Some((value * factor).round() as u64)
}

fn parse_apt_amount(line: &str) -> Option<u64> {
    let number = line.split_whitespace().find(|token| {
        token
            .trim_end_matches(',')
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',')
    })?;
    let unit = line
        .split_whitespace()
        .find(|token| matches!(*token, "B" | "kB" | "KB" | "MB" | "GB"))?;
    parse_size(number.trim_end_matches(','), unit)
}

pub fn parse_apt_simulate(output: &str, package: &str) -> Result<NativePlan, NativeError> {
    let mut plan = NativePlan::default();
    let mut already = false;
    for line in output.lines() {
        if line.contains("is already the newest version") && line.contains(package) {
            already = true;
        }
        if let Some(rest) = line.strip_prefix("Inst ")
            && let Some(open) = rest.find('(')
        {
            let name = rest[..open].trim();
            let inside = &rest[open + 1..];
            let version = inside
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_end_matches(',');
            if !name.is_empty() && !version.is_empty() {
                plan.resolved.push(format!("{name}={version}"));
            }
        }
        if line.contains("Need to get") && line.contains("archives") {
            plan.download_bytes = parse_apt_amount(line).unwrap_or(0);
        }
        if line.contains("After this operation") && line.contains("disk space will be used") {
            plan.installed_bytes = parse_apt_amount(line).unwrap_or(0);
        }
    }
    if already && plan.resolved.is_empty() {
        return Err(NativeError::new(
            "already_installed",
            format!("{package} is already installed on this host"),
        ));
    }
    if plan.resolved.is_empty() {
        return Err(NativeError::new(
            "resolve_failed",
            "the host APT resolver produced no transaction",
        ));
    }
    Ok(plan)
}

fn parse_rpm_query(line: &str) -> Option<(String, String)> {
    let mut parts = line.split('\t');
    let epoch = parts.next()?.trim();
    let version = parts.next()?.trim();
    let arch = parts.next()?.trim();
    if version.is_empty() || arch.is_empty() {
        return None;
    }
    let full = if epoch.is_empty() || epoch == "0" || epoch == "(none)" {
        version.to_owned()
    } else {
        format!("{epoch}:{version}")
    };
    Some((full, arch.to_owned()))
}

fn query_command(manager: &HostManager, package: &str) -> (&'static str, Vec<String>) {
    let (program, args): (&'static str, &[&str]) = match manager {
        HostManager::Apt { .. } => (
            "/usr/bin/dpkg-query",
            &["-W", "-f=${Status}\t${Version}\t${Architecture}\n"],
        ),
        HostManager::Dnf5 { .. } => (
            "/usr/bin/rpm",
            &["-q", "--qf", "%{EPOCHNUM}\t%{VERSION}-%{RELEASE}\t%{ARCH}\n"],
        ),
        HostManager::Pacman => ("/usr/bin/pacman", &["-Qi"]),
    };
    let args = args.iter().copied().chain([package]).map(str::to_owned).collect();
    (program, args)
}

/// Read one package query. `Ok(None)` means the tool said the package is not installed.
/// Any other failure is an error, so an unreadable database never looks like a removed app.
fn parse_query(
    manager: &HostManager,
    code: i32,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<Option<NativePackage>, NativeError> {
    let stdout = String::from_utf8_lossy(stdout);
    if code != 0 {
        let absent = match manager {
            HostManager::Apt { .. } => code == 1,
            HostManager::Dnf5 { .. } => stdout.contains("is not installed"),
            HostManager::Pacman => String::from_utf8_lossy(stderr).contains("was not found"),
        };
        if absent {
            return Ok(None);
        }
        return Err(NativeError::new(
            "host_query_failed",
            "the host package database could not be read",
        ));
    }
    let line = stdout.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
    Ok(match manager {
        HostManager::Apt { .. } => {
            let mut parts = line.split('\t');
            let status = parts.next().unwrap_or_default();
            let version = parts.next().unwrap_or_default().trim().to_owned();
            let arch = parts.next().unwrap_or_default().trim().to_owned();
            (status.contains("install ok installed") && !version.is_empty()).then_some(NativePackage { version, arch })
        }
        HostManager::Dnf5 { .. } => parse_rpm_query(line).map(|(version, arch)| NativePackage { version, arch }),
        HostManager::Pacman => {
            let field = |name: &str| {
                stdout.lines().find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    (key.trim() == name).then(|| value.trim().to_owned())
                })
            };
            field("Version")
                .zip(field("Architecture"))
                .map(|(version, arch)| NativePackage { version, arch })
        }
    })
}

pub async fn query(manager: &HostManager, package: &str) -> Result<Option<NativePackage>, NativeError> {
    let (program, args) = query_command(manager, package);
    let (code, stdout, stderr) = run(program, &args, Duration::from_secs(20)).await?;
    parse_query(manager, code, &stdout, &stderr)
}

pub fn query_sync(manager: &HostManager, package: &str) -> Result<Option<NativePackage>, NativeError> {
    let (program, args) = query_command(manager, package);
    let output = std::process::Command::new(host_path(program))
        .args(&args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| NativeError::new("host_unavailable", error.to_string()))?;
    parse_query(
        manager,
        output.status.code().unwrap_or(-1),
        &output.stdout,
        &output.stderr,
    )
}

/// Resolve the primary installed desktop entry and command after a native install.
pub async fn discover_entry(manager: &HostManager, package: &str) -> Result<NativeEntry, NativeError> {
    if package.is_empty() || package.chars().any(char::is_control) {
        return Err(NativeError::new("invalid_package", "the package name is invalid"));
    }
    let (program, args) = match manager {
        HostManager::Apt { .. } => ("/usr/bin/dpkg-query", vec!["-L".to_owned(), package.to_owned()]),
        HostManager::Dnf5 { .. } => ("/usr/bin/rpm", vec!["-ql".to_owned(), package.to_owned()]),
        HostManager::Pacman => ("/usr/bin/pacman", vec!["-Ql".to_owned(), package.to_owned()]),
    };
    let (code, stdout, _) = run(program, &args, Duration::from_secs(30)).await?;
    if code != 0 {
        return Err(NativeError::new(
            "not_installed",
            "the installed package files could not be read",
        ));
    }
    let output = String::from_utf8_lossy(&stdout);
    let mut files = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let path = match manager {
            HostManager::Pacman => line.split_once(' ').map(|(_, path)| path.trim()).unwrap_or(""),
            _ => line,
        };
        if !path.is_empty() {
            files.push(path.to_owned());
        }
    }
    let mut desktops = Vec::new();
    for path in &files {
        if path.ends_with(".desktop")
            && path.contains("/applications/")
            && let Ok(text) = std::fs::read_to_string(host_path(path))
            && let Some(parsed) = crate::services::packages::desktop::parse(path, &text)
        {
            desktops.push(parsed);
        }
    }
    if let Some(chosen) = crate::services::packages::desktop::choose(desktops, package) {
        let mut command = chosen.command;
        if let Some(first) = command.first_mut()
            && !first.starts_with('/')
        {
            let candidate = format!("/usr/bin/{first}");
            if files.iter().any(|path| path == &candidate) {
                *first = candidate;
            }
        }
        return Ok(NativeEntry {
            entry_id: chosen.path,
            executable: command,
            display_name: chosen.name,
        });
    }
    let expected = format!("/usr/bin/{package}");
    if files.iter().any(|path| path == &expected) {
        return Ok(NativeEntry {
            entry_id: expected.clone(),
            executable: vec![expected],
            display_name: None,
        });
    }
    for path in &files {
        if (path.starts_with("/usr/bin/") || path.starts_with("/usr/games/"))
            && std::fs::metadata(host_path(path)).is_ok_and(|metadata| {
                use std::os::unix::fs::PermissionsExt;
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        {
            return Ok(NativeEntry {
                entry_id: path.clone(),
                executable: vec![path.clone()],
                display_name: None,
            });
        }
    }
    Err(NativeError::new(
        "no_entrypoint",
        "the installed package has no desktop entry or executable",
    ))
}

pub async fn resolve(
    manager: &HostManager,
    payload: &Path,
    package: &str,
    version: &str,
    arch: &str,
    scratch: &Path,
) -> Result<NativePlan, NativeError> {
    if !manager.accepts_arch(arch) {
        return Err(NativeError::new(
            "incompatible_arch",
            format!("{} packages do not fit this host architecture", manager.id()),
        ));
    }
    let payload_text = payload.display().to_string();
    let mut plan = match manager {
        HostManager::Apt { .. } => {
            let (code, stdout, stderr) = run(
                "/usr/bin/apt-get",
                &[
                    "-s".to_owned(),
                    "--no-install-recommends".to_owned(),
                    "-o".to_owned(),
                    "Debug::NoLocking=1".to_owned(),
                    "install".to_owned(),
                    payload_text.clone(),
                ],
                Duration::from_secs(120),
            )
            .await?;
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            );
            if code != 0 {
                return Err(NativeError::new(
                    "resolve_failed",
                    format!(
                        "the host APT resolver rejected the request: {}",
                        output_tail(&stdout, &stderr)
                    ),
                ));
            }
            parse_apt_simulate(&text, package)?
        }
        HostManager::Dnf5 { .. } => {
            for dir in ["txn", "cache", "tmp"] {
                std::fs::create_dir_all(scratch.join(dir))
                    .map_err(|error| NativeError::new("storage_failed", error.to_string()))?;
            }
            let txn = scratch.join("txn");
            let (code, stdout, stderr) = run(
                "/usr/bin/dnf5",
                &[
                    format!("--setopt=cachedir={}", scratch.join("cache").display()),
                    format!("--setopt=persistdir={}", scratch.join("tmp").display()),
                    "--setopt=install_weak_deps=False".to_owned(),
                    "--setopt=localpkg_gpgcheck=0".to_owned(),
                    "-y".to_owned(),
                    "install".to_owned(),
                    // Without this, dnf5 refuses to plan for a user who is not root.
                    "--downloadonly".to_owned(),
                    format!("--store={}", txn.display()),
                    payload_text.clone(),
                ],
                Duration::from_secs(300),
            )
            .await?;
            if code != 0 {
                return Err(NativeError::new(
                    "resolve_failed",
                    format!(
                        "the host DNF5 resolver rejected the request: {}",
                        output_tail(&stdout, &stderr)
                    ),
                ));
            }
            let transaction = std::fs::read_to_string(txn.join("transaction.json"))
                .map_err(|_| NativeError::new("resolve_failed", "the DNF5 transaction was not stored"))?;
            let parsed = crate::services::packages::dnf::parse_transaction(&transaction)
                .map_err(|error| NativeError::new("resolve_failed", error.message))?;
            if !parsed.other.is_empty() {
                return Err(NativeError::new(
                    "unapproved_transaction",
                    "the host DNF5 resolver requested a non-install action",
                ));
            }
            let installed_bytes = std::fs::read_dir(txn.join("packages"))
                .map(|entries| {
                    entries
                        .flatten()
                        .filter_map(|entry| entry.metadata().ok().map(|meta| meta.len()))
                        .sum()
                })
                .unwrap_or(0);
            NativePlan {
                resolved: parsed.install,
                download_bytes: installed_bytes,
                installed_bytes,
                warnings: Vec::new(),
            }
        }
        HostManager::Pacman => {
            let (code, stdout, stderr) = run(
                "/usr/bin/pacman",
                &[
                    "-U".to_owned(),
                    "--print".to_owned(),
                    "--print-format".to_owned(),
                    "%n %v %s".to_owned(),
                    payload_text.clone(),
                ],
                Duration::from_secs(120),
            )
            .await?;
            if code != 0 {
                return Err(NativeError::new(
                    "resolve_failed",
                    format!(
                        "the host pacman resolver rejected the request: {}",
                        output_tail(&stdout, &stderr)
                    ),
                ));
            }
            let mut plan = NativePlan::default();
            for line in String::from_utf8_lossy(&stdout).lines() {
                let mut parts = line.split_whitespace();
                let name = parts.next().unwrap_or_default();
                let version = parts.next().unwrap_or_default();
                let size: u64 = parts.next().unwrap_or_default().parse().unwrap_or(0);
                if !name.is_empty() && !version.is_empty() {
                    plan.resolved.push(format!("{name} {version}"));
                    plan.download_bytes = plan.download_bytes.saturating_add(size);
                }
            }
            if plan.resolved.is_empty() {
                return Err(NativeError::new(
                    "resolve_failed",
                    "the host pacman resolver produced no transaction",
                ));
            }
            plan
        }
    };
    match query(manager, package).await? {
        Some(installed) if installed.version == version => {
            return Err(NativeError::new(
                "already_installed",
                format!("{package} {version} is already installed on this host"),
            ));
        }
        Some(installed) => {
            plan.warnings.push(format!(
                "This replaces {package} {} on this computer with {version} from your file.",
                installed.version
            ));
        }
        None => {}
    }
    Ok(plan)
}

pub async fn install(
    manager: &HostManager,
    payload: &Path,
    package: &str,
    version: &str,
    authorized_marker: Option<&Path>,
    log_path: Option<&Path>,
) -> Result<(), NativeError> {
    let payload_text = payload.display().to_string();
    match manager {
        HostManager::Apt { .. } => {
            run_privileged(
                "/usr/bin/apt-get",
                &[
                    "-y".to_owned(),
                    "--no-install-recommends".to_owned(),
                    "install".to_owned(),
                    payload_text,
                ],
                Duration::from_secs(600),
                authorized_marker,
                log_path,
            )
            .await?;
        }
        HostManager::Dnf5 { .. } => {
            run_privileged(
                "/usr/bin/dnf5",
                &[
                    "--setopt=install_weak_deps=False".to_owned(),
                    "--setopt=localpkg_gpgcheck=0".to_owned(),
                    "-y".to_owned(),
                    "install".to_owned(),
                    payload_text,
                ],
                Duration::from_secs(600),
                authorized_marker,
                log_path,
            )
            .await?;
        }
        HostManager::Pacman => {
            run_privileged(
                "/usr/bin/pacman",
                &["-U".to_owned(), "--noconfirm".to_owned(), payload_text],
                Duration::from_secs(600),
                authorized_marker,
                log_path,
            )
            .await?;
        }
    }
    let installed = query(manager, package)
        .await?
        .ok_or_else(|| NativeError::new("install_failed", "the host package manager did not install the package"))?;
    if installed.version != version {
        return Err(NativeError::new(
            "identity_changed",
            format!("the host installed {} instead of {version}", installed.version),
        ));
    }
    Ok(())
}

pub async fn remove(
    manager: &HostManager,
    package: &str,
    authorized_marker: Option<&Path>,
    log_path: Option<&Path>,
) -> Result<(), NativeError> {
    let args = match manager {
        HostManager::Apt { .. } => vec!["-y".to_owned(), "remove".to_owned(), package.to_owned()],
        HostManager::Dnf5 { .. } => vec!["-y".to_owned(), "remove".to_owned(), package.to_owned()],
        HostManager::Pacman => vec!["-R".to_owned(), "--noconfirm".to_owned(), package.to_owned()],
    };
    let program = match manager {
        HostManager::Apt { .. } => "/usr/bin/apt-get",
        HostManager::Dnf5 { .. } => "/usr/bin/dnf5",
        HostManager::Pacman => "/usr/bin/pacman",
    };
    run_privileged(program, &args, Duration::from_secs(600), authorized_marker, log_path).await?;
    if query(manager, package).await?.is_some() {
        return Err(NativeError::new(
            "remove_failed",
            "the host package is still installed after removal",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_maps_supported_hosts() {
        assert_eq!(
            parse_os_release("ID=pika\nID_LIKE=debian\nVERSION_CODENAME=nest\n"),
            Some(HostManager::Apt {
                codename: "nest".to_owned()
            })
        );
        assert_eq!(
            parse_os_release("ID=ubuntu\nID_LIKE=debian\nUBUNTU_CODENAME=noble\nVERSION_CODENAME=noble\n"),
            Some(HostManager::Apt {
                codename: "noble".to_owned()
            })
        );
        assert_eq!(
            parse_os_release("ID=fedora\nVERSION_ID=43\n"),
            Some(HostManager::Dnf5 {
                release: "43".to_owned()
            })
        );
        assert_eq!(parse_os_release("ID=arch\n"), Some(HostManager::Pacman));
        assert_eq!(parse_os_release("ID=alpine\n"), None);
    }

    #[test]
    fn apt_simulation_lists_transaction_and_sizes() {
        let output = "Reading package lists...\nInst desk-clock (2.4.0-1ubuntu1 local [amd64])\nInst zenity (4.0.1-1build3 Ubuntu:24.04/noble [amd64])\nNeed to get 1,234 kB of archives.\nAfter this operation, 4,096 kB of additional disk space will be used.\n";
        let plan = parse_apt_simulate(output, "desk-clock").unwrap();
        assert_eq!(plan.resolved, vec!["desk-clock=2.4.0-1ubuntu1", "zenity=4.0.1-1build3"]);
        assert_eq!(plan.download_bytes, 1_234_000);
        assert_eq!(plan.installed_bytes, 4_096_000);
    }

    #[test]
    fn privileged_marker_wrapper_quotes_arguments_safely() {
        let args = privileged_arguments(
            "/usr/bin/apt-get",
            &["LC_ALL=C".to_owned()],
            &["-y".to_owned(), "install".to_owned()],
            Some(Path::new("/tmp/aio-auth-test")),
        );
        assert_eq!(args[0], "/bin/sh");
        assert_eq!(args[1], "-c");
        assert!(args[2].contains("touch"));
        assert_eq!(args[3], "aio-auth");
        assert_eq!(args[4], "/tmp/aio-auth-test");
        assert_eq!(args[5], "/usr/bin/env");
        assert_eq!(args[6], "LC_ALL=C");
        assert_eq!(args[7], "/usr/bin/apt-get");
        assert_eq!(args[8], "-y");
        assert_eq!(args[9], "install");
    }

    #[test]
    fn rpm_query_normalizes_missing_epochs() {
        assert_eq!(
            parse_rpm_query("0\t1.2.3-1.fc43\tx86_64"),
            Some(("1.2.3-1.fc43".to_owned(), "x86_64".to_owned()))
        );
        assert_eq!(
            parse_rpm_query("(none)\t1.2.3-1.fc43\tx86_64"),
            Some(("1.2.3-1.fc43".to_owned(), "x86_64".to_owned()))
        );
        assert_eq!(
            parse_rpm_query("2\t1.2.3-1.fc43\tx86_64"),
            Some(("2:1.2.3-1.fc43".to_owned(), "x86_64".to_owned()))
        );
        assert_eq!(parse_rpm_query("0\t\tx86_64"), None);
    }

    #[test]
    fn package_queries_tell_missing_from_unreadable() {
        let apt = HostManager::Apt {
            codename: "noble".to_owned(),
        };
        let dnf = HostManager::Dnf5 {
            release: "43".to_owned(),
        };
        let package = |version: &str, arch: &str| {
            Some(NativePackage {
                version: version.to_owned(),
                arch: arch.to_owned(),
            })
        };
        assert_eq!(
            parse_query(&apt, 0, b"install ok installed\t2:1.0-1\tall\n", b"").unwrap(),
            package("2:1.0-1", "all")
        );
        assert_eq!(parse_query(&apt, 1, b"", b"no packages found").unwrap(), None);
        assert_eq!(parse_query(&apt, 2, b"", b"").unwrap_err().code, "host_query_failed");
        assert_eq!(
            parse_query(&dnf, 1, b"package desk-clock is not installed\n", b"").unwrap(),
            None
        );
        assert_eq!(parse_query(&dnf, 1, b"", b"").unwrap_err().code, "host_query_failed");
        let info = b"Name            : desk-clock\nVersion         : 1:1.0-1\nArchitecture    : any\n";
        assert_eq!(
            parse_query(&HostManager::Pacman, 0, info, b"").unwrap(),
            package("1:1.0-1", "any")
        );
        assert_eq!(
            parse_query(&HostManager::Pacman, 1, b"", b"error: package 'x' was not found").unwrap(),
            None
        );
    }

    #[test]
    fn apt_simulation_detects_already_installed() {
        let output =
            "aio-pac-manager is already the newest version (0.1.0-1).\n0 upgraded, 0 newly installed, 0 to remove.\n";
        let error = parse_apt_simulate(output, "aio-pac-manager").unwrap_err();
        assert_eq!(error.code, "already_installed");
    }
}
