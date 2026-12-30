//! Launching and revealing an installed AppImage copy without the manager UI.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use rusqlite::{Connection, OpenFlags};

use crate::models::Installation;
use crate::services::installations;
use crate::services::library::{AppLock, DesktopPaths, app_lock, desktop_data_dir};
use crate::services::observed::{self, Observed};
use crate::services::packages::appimage::{self, FUSE_DEVICE};
use crate::services::packages::guest;

#[derive(Debug, Clone)]
pub struct LaunchRecord {
    pub installation_key: String,
    pub provider: String,
    pub state: String,
    pub receipt_json: Option<String>,
    pub receipt_digest: Option<String>,
}

impl From<Installation> for LaunchRecord {
    fn from(installation: Installation) -> Self {
        Self {
            installation_key: installation.public_key,
            provider: installation.provider,
            state: installation.state,
            receipt_json: installation.receipt_json,
            receipt_digest: installation.receipt_digest,
        }
    }
}

#[derive(Debug)]
pub struct LaunchError {
    pub code: &'static str,
    pub message: String,
}

impl LaunchError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug)]
pub struct Launched {
    pub child: Child,
    _lock: AppLock,
}

impl Launched {
    pub fn wait(mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.wait()
    }
}

/// Verify the recorded copy and start it through the desktop-provided environment.
pub fn launch_record(
    paths: &DesktopPaths,
    applications: &Path,
    record: &LaunchRecord,
) -> Result<Launched, LaunchError> {
    launch_record_with_args(paths, applications, record, &[])
}

pub fn launch_record_with_args(
    paths: &DesktopPaths,
    applications: &Path,
    record: &LaunchRecord,
    arguments: &[String],
) -> Result<Launched, LaunchError> {
    let runtime = appimage::fuse_available(Path::new(FUSE_DEVICE));
    launch_with_arguments(paths, applications, record, runtime, arguments)
}

pub fn launch_with(
    paths: &DesktopPaths,
    applications: &Path,
    record: &LaunchRecord,
    runtime_available: bool,
) -> Result<Launched, LaunchError> {
    launch_with_arguments(paths, applications, record, runtime_available, &[])
}

fn launch_with_arguments(
    paths: &DesktopPaths,
    applications: &Path,
    record: &LaunchRecord,
    runtime_available: bool,
    arguments: &[String],
) -> Result<Launched, LaunchError> {
    if arguments.iter().any(|part| part.chars().any(char::is_control)) {
        return Err(LaunchError::new("invalid_argument", "a file argument is invalid"));
    }
    let receipt = verify_record(paths, applications, record)?;
    if record.provider == guest::PROVIDER {
        let crate::services::library::Locator::Guest {
            image_id,
            profile_digest,
            executable,
            ..
        } = &receipt.locator
        else {
            return Err(LaunchError::new(
                "invalid_locator",
                "the recorded entry is not a guest image",
            ));
        };
        let profile = guest::profile_by_digest(profile_digest).ok_or_else(|| {
            LaunchError::new(
                "profile_changed",
                "the guest profile changed since this app was installed",
            )
        })?;
        let lock = app_lock(paths, &record.installation_key, false, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => {
                LaunchError::new("in_use", "this installation is being changed right now")
            }
            other => LaunchError::new("lock_failed", other.to_string()),
        })?;
        let spec = guest::LaunchSpec {
            image_id: image_id.clone(),
            operation_key: receipt.operation_key.clone(),
            installation_key: record.installation_key.clone(),
            home: paths.user_data.join(&record.installation_key),
            executable: executable.clone(),
            arguments: arguments.to_vec(),
        };
        let launched =
            guest::launch_for(profile, &spec).map_err(|error| LaunchError::new(error.code, error.message))?;
        return Ok(Launched {
            child: launched.child,
            _lock: lock,
        });
    }
    if record.provider == crate::services::packages::host::PROVIDER_NATIVE {
        let crate::services::library::Locator::Native { executable, .. } = &receipt.locator else {
            return Err(LaunchError::new(
                "invalid_locator",
                "the recorded entry is not a native package",
            ));
        };
        let program = executable
            .first()
            .ok_or_else(|| LaunchError::new("invalid_locator", "the native executable is missing"))?;
        let lock = app_lock(paths, &record.installation_key, false, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => {
                LaunchError::new("in_use", "this installation is being changed right now")
            }
            other => LaunchError::new("lock_failed", other.to_string()),
        })?;
        let mut command = Command::new(crate::services::packages::host::host_path(program));
        command
            .args(&executable[1..])
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env_clear();
        if let Some(home) = std::env::var_os("HOME") {
            command.current_dir(home);
        }
        for (name, value) in ordinary_environment() {
            command.env(name, value);
        }
        let child = command.spawn().map_err(|error| {
            let code = if error.kind() == std::io::ErrorKind::PermissionDenied {
                "not_executable"
            } else {
                "launch_failed"
            };
            LaunchError::new(code, format!("the host package could not start: {error}"))
        })?;
        return Ok(Launched { child, _lock: lock });
    }
    if record.provider == installations::FLATPAK_PROVIDER {
        #[cfg(feature = "flatpak")]
        {
            let crate::services::library::Locator::Flatpak { reference, .. } = &receipt.locator else {
                return Err(LaunchError::new(
                    "invalid_locator",
                    "the recorded entry is not a Flatpak ref",
                ));
            };
            let lock = app_lock(paths, &record.installation_key, false, false).map_err(|error| match error {
                crate::services::library::LibraryError::InUse => {
                    LaunchError::new("in_use", "this installation is being changed right now")
                }
                other => LaunchError::new("lock_failed", other.to_string()),
            })?;
            let child = crate::services::packages::flatpak::launch(reference)
                .map_err(|error| LaunchError::new(error.code, error.message))?;
            return Ok(Launched { child, _lock: lock });
        }
        #[cfg(not(feature = "flatpak"))]
        return Err(LaunchError::new(
            "provider_unavailable",
            "this build does not include the Flatpak provider",
        ));
    }
    if !runtime_available {
        return Err(LaunchError::new(
            "missing_runtime",
            "FUSE is not available, so this AppImage cannot start. Nothing was extracted or substituted.",
        ));
    }
    let lock = app_lock(paths, &record.installation_key, false, false).map_err(|error| match error {
        crate::services::library::LibraryError::InUse => {
            LaunchError::new("in_use", "this installation is being changed right now")
        }
        other => LaunchError::new("lock_failed", other.to_string()),
    })?;

    let app_dir = paths.app_dir(&record.installation_key);
    let (entry, working_dir) = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, working_dir } => (entry, working_dir),
        _ => {
            return Err(LaunchError::new(
                "invalid_locator",
                "the recorded entry is not portable",
            ));
        }
    };
    let payload = app_dir.join(entry);
    let working_dir = working_dir
        .as_ref()
        .map(|directory| app_dir.join(directory))
        .unwrap_or_else(|| app_dir.clone());
    let mut command = Command::new(&payload);
    command
        .args(arguments)
        .current_dir(&working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_clear();
    for (name, value) in ordinary_environment() {
        command.env(name, value);
    }
    let mut child = command.spawn().map_err(|error| {
        let code = if error.kind() == std::io::ErrorKind::PermissionDenied {
            "not_executable"
        } else {
            "launch_failed"
        };
        LaunchError::new(code, format!("the installed copy could not start: {error}"))
    })?;
    if record.provider == installations::PROVIDER
        && appimage::lacks_fuse2(&payload, &FUSE2_DIRS.map(Path::new))
        && stopped_early(&mut child)
    {
        return Err(LaunchError::new(
            "missing_runtime",
            "This AppImage needs the FUSE 2 library, which is not installed. Install your system's package for it (libfuse2t64 or libfuse2 on Ubuntu and Debian, fuse-libs on Fedora, fuse2 on Arch), then open the app again.",
        ));
    }
    Ok(Launched { child, _lock: lock })
}

const FUSE2_DIRS: [&str; 6] = [
    "/lib/x86_64-linux-gnu",
    "/usr/lib/x86_64-linux-gnu",
    "/lib64",
    "/usr/lib64",
    "/usr/lib",
    "/usr/local/lib",
];

fn stopped_early(child: &mut Child) -> bool {
    for _ in 0..20 {
        match child.try_wait() {
            Ok(Some(status)) => return !status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
    false
}

/// Reveal `apps/<installationKey>/` in the user's file manager.
pub fn reveal_record(paths: &DesktopPaths, applications: &Path, record: &LaunchRecord) -> Result<(), LaunchError> {
    verify_record(paths, applications, record)?;
    let app_dir = paths.app_dir(&record.installation_key);
    Command::new("xdg-open")
        .arg(&app_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| LaunchError::new("reveal_failed", format!("the folder could not be opened: {error}")))?;
    Ok(())
}

fn verify_record(
    paths: &DesktopPaths,
    applications: &Path,
    record: &LaunchRecord,
) -> Result<crate::services::library::Receipt, LaunchError> {
    if record.provider == guest::PROVIDER {
        return verify_guest_record(paths, record);
    }
    if record.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return verify_native_record(paths, record);
    }
    if record.provider == installations::FLATPAK_PROVIDER {
        return verify_flatpak_record(paths, record);
    }
    if !matches!(
        record.provider.as_str(),
        installations::PROVIDER | installations::TAR_PROVIDER
    ) {
        return Err(LaunchError::new(
            "unsupported_provider",
            "this provider cannot be started",
        ));
    }
    installations::verify_installed_copy(
        paths,
        applications,
        &record.installation_key,
        &record.state,
        record.receipt_json.as_deref(),
        record.receipt_digest.as_deref(),
    )
    .map_err(|code| LaunchError::new(code, launch_message(code)))
}

fn verify_guest_record(
    paths: &DesktopPaths,
    record: &LaunchRecord,
) -> Result<crate::services::library::Receipt, LaunchError> {
    if record.state != "installed" {
        return Err(LaunchError::new("not_installed", launch_message("not_installed")));
    }
    let stored = record
        .receipt_json
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    let receipt: crate::services::library::Receipt = serde_json::from_str(stored)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    receipt
        .validate()
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    if receipt.installation_key != record.installation_key {
        return Err(LaunchError::new("receipt_mismatch", "the installation receipt changed"));
    }
    let expected = record
        .receipt_digest
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    if crate::services::library::receipt_digest(&receipt)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?
        != expected
    {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    let app_dir = paths.app_dir(&record.installation_key);
    let (bytes, disk_receipt) = crate::services::library::read_receipt_in(&app_dir)
        .map_err(|_| LaunchError::new("missing_receipt", "the installation receipt is missing"))?;
    if crate::services::library::sha256_hex(&bytes) != expected {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        executable,
        ..
    } = &disk_receipt.locator
    else {
        return Err(LaunchError::new(
            "invalid_locator",
            "the recorded entry is not a guest image",
        ));
    };
    let profile = guest::profile_by_digest(profile_digest).ok_or_else(|| {
        LaunchError::new(
            "profile_changed",
            "the guest profile changed since this app was installed",
        )
    })?;
    let labels = guest::labels_for(
        profile,
        &disk_receipt.operation_key,
        &record.installation_key,
        "installed",
    );
    guest::verify_image_sync(image_id, image_id, &labels)
        .map_err(|error| LaunchError::new(error.code, error.message))?;
    if executable.is_empty() {
        return Err(LaunchError::new("invalid_locator", "the guest executable is missing"));
    }
    Ok(disk_receipt)
}

fn verify_native_record(
    paths: &DesktopPaths,
    record: &LaunchRecord,
) -> Result<crate::services::library::Receipt, LaunchError> {
    use crate::services::packages::host;
    if record.state != "installed" {
        return Err(LaunchError::new("not_installed", "this package is not installed"));
    }
    let stored = record
        .receipt_json
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    let receipt: crate::services::library::Receipt = serde_json::from_str(stored)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    receipt
        .validate()
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    if receipt.installation_key != record.installation_key {
        return Err(LaunchError::new("receipt_mismatch", "the installation receipt changed"));
    }
    let expected = record
        .receipt_digest
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    if crate::services::library::receipt_digest(&receipt)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?
        != expected
    {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    let app_dir = paths.app_dir(&record.installation_key);
    let (bytes, disk_receipt) = crate::services::library::read_receipt_in(&app_dir)
        .map_err(|_| LaunchError::new("missing_receipt", "the installation receipt is missing"))?;
    if crate::services::library::sha256_hex(&bytes) != expected {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    let crate::services::library::Locator::Native {
        package, executable, ..
    } = &disk_receipt.locator
    else {
        return Err(LaunchError::new(
            "invalid_locator",
            "the recorded entry is not a native package",
        ));
    };
    let host_manager = host::detect()
        .ok_or_else(|| LaunchError::new("host_manager_changed", "the host package manager is not available"))?;
    let found = host::query_sync(&host_manager, package);
    same_app(observed::host(&disk_receipt.locator, &host_manager, found))?;
    if !executable.first().is_some_and(|path| host::host_path(path).exists()) {
        return Err(LaunchError::new(
            "missing_entry",
            "the program moved or is missing; check this app on the Installed page",
        ));
    }
    Ok(disk_receipt)
}

/// The same app may be started at any version its own package manager installed.
fn same_app(observed: Observed) -> Result<(), LaunchError> {
    match observed {
        Observed::Exact | Observed::Updated(_) => Ok(()),
        Observed::Absent(code) => Err(LaunchError::new(
            code,
            "this app was removed outside AIO PAC Manager; check it on the Installed page",
        )),
        Observed::Different(code) => Err(LaunchError::new(
            code,
            "a different app is installed under this name; check it on the Installed page",
        )),
        Observed::Unavailable(code) => Err(LaunchError::new(
            code,
            "the package manager for this app did not answer; try again",
        )),
    }
}

fn verify_flatpak_record(
    paths: &DesktopPaths,
    record: &LaunchRecord,
) -> Result<crate::services::library::Receipt, LaunchError> {
    if record.state != "installed" {
        return Err(LaunchError::new("not_installed", launch_message("not_installed")));
    }
    let stored = record
        .receipt_json
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    let receipt: crate::services::library::Receipt = serde_json::from_str(stored)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    receipt
        .validate()
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?;
    if receipt.installation_key != record.installation_key {
        return Err(LaunchError::new("receipt_mismatch", "the installation receipt changed"));
    }
    let expected = record
        .receipt_digest
        .as_deref()
        .ok_or_else(|| LaunchError::new("invalid_receipt", "the installation receipt is missing"))?;
    if crate::services::library::receipt_digest(&receipt)
        .map_err(|_| LaunchError::new("invalid_receipt", "the installation receipt is invalid"))?
        != expected
    {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    let app_dir = paths.app_dir(&record.installation_key);
    let (bytes, disk_receipt) = crate::services::library::read_receipt_in(&app_dir)
        .map_err(|_| LaunchError::new("missing_receipt", "the installation receipt is missing"))?;
    if crate::services::library::sha256_hex(&bytes) != expected {
        return Err(LaunchError::new("receipt_changed", "the installation receipt changed"));
    }
    #[cfg(feature = "flatpak")]
    {
        let crate::services::library::Locator::Flatpak { scope, reference, .. } = &disk_receipt.locator else {
            return Err(LaunchError::new(
                "invalid_locator",
                "the recorded entry is not a Flatpak ref",
            ));
        };
        if scope != "user" {
            return Err(LaunchError::new(
                "invalid_locator",
                "only user Flatpak refs can be launched",
            ));
        }
        let found = crate::services::packages::flatpak::observe(reference)
            .map(|found| found.map(|found| (found.origin, found.commit)))
            .map_err(|error| error.code);
        same_app(observed::flatpak(&disk_receipt.locator, found))?;
        Ok(disk_receipt)
    }
    #[cfg(not(feature = "flatpak"))]
    {
        let _ = &disk_receipt;
        Err(LaunchError::new(
            "provider_unavailable",
            "this build does not include the Flatpak provider",
        ))
    }
}

fn launch_message(code: &'static str) -> &'static str {
    match code {
        "not_installed" => "this installation is not installed",
        "missing_payload" => "the installed copy is missing",
        "not_executable" => "the installed copy is not executable",
        "changed_payload" | "inventory_changed" => {
            "this app's files changed after it was installed; check it on the Installed page"
        }
        "invalid_receipt" | "invalid_inventory" | "missing_inventory" => {
            "the manager's record of this app is damaged; check it on the Installed page"
        }
        "missing_receipt" => "the installation receipt is missing",
        "receipt_changed" => "the installation receipt changed",
        "missing_export" => "the desktop entry is missing",
        _ => "the installation could not be verified",
    }
}

fn ordinary_environment() -> Vec<(OsString, OsString)> {
    const KEEP: &[&str] = &[
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "SHELL",
        "LANG",
        "LANGUAGE",
        "TERM",
        "TZ",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_DATA_DIRS",
        "XDG_CONFIG_DIRS",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
    ];
    std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            KEEP.contains(&name.as_ref()) || name.starts_with("LC_")
        })
        .collect()
}

/// Entry point for `--launch <installationKey> [files...]` from an exported desktop entry.
pub fn run_cli(installation_key: &str, arguments: &[String]) -> i32 {
    let data_dir = match desktop_data_dir() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("AIO PAC Manager: {error}");
            return 2;
        }
    };
    let paths = DesktopPaths::from_data_dir(data_dir);
    let record = match load_record(&paths.database, installation_key) {
        Ok(record) => record,
        Err(error) => {
            eprintln!("AIO PAC Manager: {}", error.message);
            return 2;
        }
    };
    let applications = match installations::applications_dir() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("AIO PAC Manager: {error}");
            return 2;
        }
    };
    match launch_record_with_args(&paths, &applications, &record, arguments) {
        Ok(launched) => match launched.wait() {
            Ok(status) => status.code().unwrap_or(0),
            Err(error) => {
                eprintln!("AIO PAC Manager: the application could not be waited for: {error}");
                2
            }
        },
        Err(error) => {
            eprintln!("AIO PAC Manager: {}", error.message);
            2
        }
    }
}

fn load_record(database: &Path, installation_key: &str) -> Result<LaunchRecord, LaunchError> {
    if installation_key.len() != 32
        || !installation_key
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(LaunchError::new("invalid_key", "the installation key is invalid"));
    }
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| LaunchError::new("schema", "Open AIO PAC Manager once to finish setup."))?;
    connection
        .query_row(
            "SELECT provider, state, receipt_json, receipt_digest FROM installations WHERE public_key = ?1",
            [installation_key],
            |row| {
                Ok(LaunchRecord {
                    installation_key: installation_key.to_owned(),
                    provider: row.get(0)?,
                    state: row.get(1)?,
                    receipt_json: row.get(2)?,
                    receipt_digest: row.get(3)?,
                })
            },
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => {
                LaunchError::new("unknown_installation", "this installation does not exist")
            }
            _ => LaunchError::new("schema", "Open AIO PAC Manager once to finish setup."),
        })
}

#[must_use]
pub fn managed_copy_dir(paths: &DesktopPaths, installation_key: &str) -> PathBuf {
    paths.app_dir(installation_key)
}
