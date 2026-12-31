use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use rustix::fs::{FlockOperation, flock};
use rustix::process::geteuid;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DATA_DIR_NAME: &str = "com.kp.aiopacmanager";
pub const DATABASE_FILE: &str = "aio-pac-manager.sqlite";
const RECEIPT_LIMIT: usize = 64 * 1024;

/// Every migration compiled into the first supported release schema.
pub const KNOWN_MIGRATIONS: [&str; 11] = [
    "0001_01_01_000000_create_users_table",
    "0001_01_01_000001_create_cache_table",
    "0001_01_01_000002_create_jobs_table",
    "2026_12_12_000000_create_installations_table",
    "2026_12_12_010000_create_operations_tables",
    "2026_12_12_020000_create_sources_table",
    "2026_12_12_030000_create_catalog_tables",
    "2026_12_12_040000_create_directory_state_table",
    "2026_12_12_050000_add_catalog_group_columns",
    "2026_12_18_000000_add_update_bindings_and_installation_updates",
    "2026_12_31_000000_create_installation_slot_reservations_table",
];

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("another AIO PAC Manager window is already open")]
    AlreadyOpen,
    #[error("the library storage path is not safe to use")]
    UnsafePath,
    #[error("the library storage path is not usable")]
    InvalidPath,
    #[error("library storage failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("the library backup failed: {0}")]
    Backup(String),
    #[error("the installation receipt is invalid: {0}")]
    Receipt(String),
    #[error("an installation receipt already exists at this path")]
    ReceiptExists,
    #[error("the installation key is invalid")]
    InvalidKey,
    #[error("the installation is in use")]
    InUse,
    #[error("this library was created by a newer AIO PAC Manager version")]
    NewerSchema,
    #[error("the library backup is invalid: {0}")]
    InvalidBackup(String),
    #[error("no verified library backup is available")]
    NoBackup,
}

#[derive(Debug, Clone)]
pub struct DesktopPaths {
    pub data_dir: PathBuf,
    pub database: PathBuf,
    pub locks: PathBuf,
    pub backups: PathBuf,
    pub apps: PathBuf,
    pub staging: PathBuf,
    pub retired: PathBuf,
    pub user_data: PathBuf,
}

impl DesktopPaths {
    #[must_use]
    pub fn from_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        let locks = data_dir.join("locks");
        Self {
            database: data_dir.join(DATABASE_FILE),
            apps: data_dir.join("apps"),
            staging: data_dir.join("staging"),
            retired: data_dir.join("retired"),
            user_data: data_dir.join("user-data"),
            backups: data_dir.join("backups"),
            locks,
            data_dir,
        }
    }

    #[must_use]
    pub fn app_dir(&self, installation_key: &str) -> PathBuf {
        self.apps.join(installation_key)
    }

    #[must_use]
    pub fn app_lock(&self, installation_key: &str) -> PathBuf {
        self.locks.join("apps").join(installation_key)
    }

    #[must_use]
    pub fn staging_root(&self, key: &str) -> PathBuf {
        self.staging.join(key)
    }
}

/// Holds the exclusive desktop lock for as long as the manager runs.
#[derive(Debug)]
pub struct DesktopGuard {
    _lock: File,
    pub paths: DesktopPaths,
}

/// Holds the exclusive storage lock while an offline maintenance action runs.
#[derive(Debug)]
pub struct StorageLock {
    _file: File,
}

/// Acquire the exclusive storage lock while no manager window is open.
pub fn acquire_storage_lock(paths: &DesktopPaths) -> Result<StorageLock, LibraryError> {
    ensure_private_dir(&paths.locks)?;
    let lock = private_file(paths.locks.join("ui"))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|error| match error {
        rustix::io::Errno::WOULDBLOCK => LibraryError::AlreadyOpen,
        other => LibraryError::Io(other.into()),
    })?;
    Ok(StorageLock { _file: lock })
}

/// Holds a shared launch lock or an exclusive change lock for one installation.
#[derive(Debug)]
pub struct AppLock {
    _file: File,
}

/// Resolve the per-user data directory used by both the desktop shell and this library.
pub fn desktop_data_dir() -> Result<PathBuf, LibraryError> {
    resolve_data_dir(
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// Resolve `${XDG_DATA_HOME:-$HOME/.local/share}`, used for exported desktop entries.
pub fn desktop_data_home() -> Result<PathBuf, LibraryError> {
    resolve_data_home(
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

pub fn resolve_data_home(xdg_data_home: Option<&OsStr>, home: Option<&OsStr>) -> Result<PathBuf, LibraryError> {
    match xdg_data_home {
        Some(value) if !value.is_empty() && Path::new(value).is_absolute() => Ok(PathBuf::from(value)),
        _ => {
            let home = home.ok_or(LibraryError::InvalidPath)?;
            let home = PathBuf::from(home);
            if !home.is_absolute() {
                return Err(LibraryError::InvalidPath);
            }
            Ok(home.join(".local/share"))
        }
    }
}

pub fn resolve_data_dir(xdg_data_home: Option<&OsStr>, home: Option<&OsStr>) -> Result<PathBuf, LibraryError> {
    Ok(resolve_data_home(xdg_data_home, home)?.join(DATA_DIR_NAME))
}

/// Open the per-installation lock. Launch takes it shared, changes exclusive without waiting indefinitely.
pub fn app_lock(
    paths: &DesktopPaths,
    installation_key: &str,
    exclusive: bool,
    wait: bool,
) -> Result<AppLock, LibraryError> {
    require_public_key(installation_key)?;
    let dir = paths.locks.join("apps");
    ensure_private_dir(&dir)?;
    let path = dir.join(installation_key);
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;

    let operation = match (exclusive, wait) {
        (true, true) => FlockOperation::LockExclusive,
        (true, false) => FlockOperation::NonBlockingLockExclusive,
        (false, true) => FlockOperation::LockShared,
        (false, false) => FlockOperation::NonBlockingLockShared,
    };
    flock(&file, operation).map_err(|error| match error {
        rustix::io::Errno::WOULDBLOCK => LibraryError::InUse,
        other => LibraryError::Io(other.into()),
    })?;

    Ok(AppLock { _file: file })
}

pub(crate) fn require_public_key(value: &str) -> Result<(), LibraryError> {
    if value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(LibraryError::InvalidKey)
    }
}

/// Create the private layout, take the startup lock, and verify a pre-migration backup.
pub fn prepare(data_dir: impl AsRef<Path>) -> Result<DesktopGuard, LibraryError> {
    let data_dir = data_dir.as_ref().to_path_buf();
    ensure_private_dir(&data_dir)?;

    let locks = data_dir.join("locks");
    let backups = data_dir.join("backups");
    let apps = data_dir.join("apps");
    let staging = data_dir.join("staging");
    let retired = data_dir.join("retired");
    let user_data = data_dir.join("user-data");
    ensure_private_dir(&locks)?;
    ensure_private_dir(&backups)?;
    ensure_private_dir(&apps)?;
    ensure_private_dir(&locks.join("apps"))?;
    ensure_private_dir(&staging)?;
    ensure_private_dir(&retired)?;
    ensure_private_dir(&user_data)?;

    let lock = private_file(locks.join("ui"))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|error| match error {
        rustix::io::Errno::WOULDBLOCK => LibraryError::AlreadyOpen,
        other => LibraryError::Io(other.into()),
    })?;

    let database = data_dir.join(DATABASE_FILE);
    let paths = DesktopPaths {
        data_dir,
        database,
        locks,
        backups,
        apps,
        staging,
        retired,
        user_data,
    };

    verify_schema_compatibility(&paths)?;
    backup_before_migration(&paths)?;

    Ok(DesktopGuard { _lock: lock, paths })
}

/// Refuse a database whose recorded migrations are newer than this build understands.
pub fn verify_schema_compatibility(paths: &DesktopPaths) -> Result<(), LibraryError> {
    if !paths.database.exists() {
        return Ok(());
    }
    let connection = Connection::open_with_flags(&paths.database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let has_migrations: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    if !has_migrations {
        return Ok(());
    }
    let mut statement = connection
        .prepare("SELECT migration FROM migrations ORDER BY migration")
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let names: Vec<String> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let newest = KNOWN_MIGRATIONS[KNOWN_MIGRATIONS.len() - 1];
    if names.len() > KNOWN_MIGRATIONS.len() || names.iter().any(|name| name.as_str() > newest) {
        return Err(LibraryError::NewerSchema);
    }
    Ok(())
}

pub fn generate_key() -> String {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).expect("the operating system provides randomness");
    hex(&bytes)
}

pub fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes.as_ref());
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

pub fn ensure_private_dir(path: &Path) -> Result<(), LibraryError> {
    let existed = path.exists();
    fs::create_dir_all(path)?;

    if !existed {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
    }

    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(LibraryError::UnsafePath);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != geteuid().as_raw() {
            return Err(LibraryError::UnsafePath);
        }
    }

    Ok(())
}

fn private_file(path: PathBuf) -> Result<File, LibraryError> {
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn backup_before_migration(paths: &DesktopPaths) -> Result<(), LibraryError> {
    cleanup_incomplete_backups(&paths.backups);
    let metadata = match fs::metadata(&paths.database) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if metadata.len() == 0 {
        return Ok(());
    }

    let connection = Connection::open(&paths.database).map_err(|error| LibraryError::Backup(error.to_string()))?;
    let has_migrations: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'migrations')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    let count: i64 = if has_migrations {
        connection
            .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
            .unwrap_or(0)
    } else {
        0
    };

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let dir = paths
        .backups
        .join(format!("schema-{count}-{stamp}-{}", &generate_key()[..8]));
    fs::create_dir(&dir)?;

    let result = write_backup(&connection, &dir, count, has_migrations, stamp);
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    } else {
        rotate_backups(&paths.backups, 2);
    }
    result
}

fn cleanup_incomplete_backups(backups: &Path) {
    let Ok(entries) = fs::read_dir(backups) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("schema-") || name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() && !(path.join("database.sqlite").is_file() && path.join("summary.json").is_file()) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn rotate_backups(backups: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(backups) else {
        return;
    };
    let mut verified: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("schema-"))
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() || !path.join("database.sqlite").is_file() || !path.join("summary.json").is_file() {
                return None;
            }
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    verified.sort_by_key(|entry| std::cmp::Reverse(entry.0));

    for (_, path) in verified.into_iter().skip(keep) {
        let _ = fs::remove_dir_all(path);
    }
}

fn write_backup(
    connection: &Connection,
    dir: &Path,
    count: i64,
    has_migrations: bool,
    stamp: u64,
) -> Result<(), LibraryError> {
    let target = dir.join("database.sqlite");
    let escaped = target.to_string_lossy().replace('\'', "''");
    connection
        .execute_batch(&format!("VACUUM INTO '{escaped}'"))
        .map_err(|error| LibraryError::Backup(error.to_string()))?;

    let backup = Connection::open_with_flags(&target, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let integrity: String = backup
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    if integrity != "ok" {
        return Err(LibraryError::Backup(format!(
            "the backup failed its integrity check: {integrity}"
        )));
    }
    if has_migrations {
        let backup_count: i64 = backup
            .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
            .map_err(|error| LibraryError::Backup(error.to_string()))?;
        if backup_count != count {
            return Err(LibraryError::Backup(
                "the backup does not contain every applied migration".to_owned(),
            ));
        }
    }

    let bytes = fs::metadata(&target)?.len();
    let digest = sha256_file(&target)?;
    let summary = serde_json::json!({
        "schema": count,
        "createdAt": stamp,
        "integrity": integrity,
        "bytes": bytes,
        "sha256": digest,
    });
    fs::write(
        dir.join("summary.json"),
        serde_json::to_vec_pretty(&summary).map_err(|error| LibraryError::Backup(error.to_string()))?,
    )?;

    File::open(&target)?.sync_all()?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String, LibraryError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    pub receipt_version: u32,
    pub installation_key: String,
    pub operation_key: String,
    pub generation: u32,
    pub provider: String,
    pub profile: String,
    pub identity: ReceiptIdentity,
    pub origin: ReceiptOrigin,
    pub artifact_pin: String,
    #[serde(default)]
    pub inventory_digest: Option<String>,
    pub locator: Locator,
    #[serde(default)]
    pub exports: Vec<ReceiptExport>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptIdentity {
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptOrigin {
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub source_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Locator {
    Portable {
        entry: String,
        #[serde(default)]
        working_dir: Option<String>,
    },
    Flatpak {
        scope: String,
        #[serde(rename = "ref")]
        reference: String,
        origin: String,
        commit: String,
    },
    Guest {
        image_id: String,
        profile_digest: String,
        package_identity: String,
        entry_id: String,
        executable: Vec<String>,
        #[serde(default)]
        recipe_digest: Option<String>,
    },
    Native {
        manager: String,
        package: String,
        version: String,
        arch: String,
        entry_id: String,
        executable: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptExport {
    pub kind: String,
    pub name: String,
    pub digest: String,
}

impl Receipt {
    pub fn validate(&self) -> Result<(), LibraryError> {
        if self.receipt_version != 1 {
            return Err(LibraryError::Receipt(format!(
                "unsupported receipt version {}",
                self.receipt_version
            )));
        }
        require_key("installationKey", &self.installation_key)?;
        require_key("operationKey", &self.operation_key)?;
        require_hash("artifactPin", &self.artifact_pin)?;
        if let Some(digest) = &self.inventory_digest {
            require_hash("inventoryDigest", digest)?;
        }
        if !matches!(
            self.provider.as_str(),
            "appimage" | "tar" | "flatpak" | "guest" | "native" | "apt" | "dnf" | "pacman" | "aur" | "apk"
        ) {
            return Err(LibraryError::Receipt(format!("unknown provider {}", self.provider)));
        }
        require_text("profile", &self.profile)?;
        require_text("identity.nativeId", &self.identity.native_id)?;
        require_text("identity.version", &self.identity.version)?;
        require_text("identity.arch", &self.identity.arch)?;
        require_text("identity.channel", &self.identity.channel)?;
        require_text("origin.kind", &self.origin.kind)?;
        require_text("origin.label", &self.origin.label)?;
        if let Some(source_key) = &self.origin.source_key {
            require_key("origin.sourceKey", source_key)?;
        }
        self.locator.validate()?;
        for export in &self.exports {
            require_text("export.kind", &export.kind)?;
            if export.name.contains('/') || export.name.contains('\\') || export.name == "." || export.name == ".." {
                return Err(LibraryError::Receipt("an export name is unsafe".to_owned()));
            }
            require_hash("export.digest", &export.digest)?;
        }
        Ok(())
    }
}

impl Locator {
    fn validate(&self) -> Result<(), LibraryError> {
        match self {
            Self::Portable { entry, working_dir } => {
                if !is_safe_relative(entry) {
                    return Err(LibraryError::Receipt("the portable entry path is unsafe".to_owned()));
                }
                if let Some(working_dir) = working_dir
                    && !is_safe_relative(working_dir)
                {
                    return Err(LibraryError::Receipt(
                        "the portable working directory is unsafe".to_owned(),
                    ));
                }
            }
            Self::Flatpak {
                scope,
                reference,
                origin,
                commit,
            } => {
                if scope != "user" {
                    return Err(LibraryError::Receipt(
                        "only user Flatpak scopes are supported".to_owned(),
                    ));
                }
                require_text("locator.ref", reference)?;
                require_text("locator.origin", origin)?;
                require_hash("locator.commit", commit)?;
            }
            Self::Guest {
                image_id,
                profile_digest,
                package_identity,
                entry_id,
                executable,
                recipe_digest,
            } => {
                require_hash("locator.imageId", image_id.trim_start_matches("sha256:"))?;
                if !image_id.starts_with("sha256:") {
                    return Err(LibraryError::Receipt(
                        "the guest image id must be a sha256 digest".to_owned(),
                    ));
                }
                require_hash("locator.profileDigest", profile_digest)?;
                require_text("locator.packageIdentity", package_identity)?;
                require_key("locator.entryId", entry_id)?;
                if executable.is_empty() {
                    return Err(LibraryError::Receipt("the guest executable is missing".to_owned()));
                }
                for part in executable {
                    require_text("locator.executable", part)?;
                }
                if let Some(digest) = recipe_digest {
                    require_hash("locator.recipeDigest", digest)?;
                }
            }
            Self::Native {
                manager,
                package,
                version,
                arch,
                entry_id,
                executable,
            } => {
                if !matches!(manager.as_str(), "apt" | "dnf5" | "pacman") {
                    return Err(LibraryError::Receipt("the native manager is not supported".to_owned()));
                }
                require_text("locator.package", package)?;
                require_text("locator.version", version)?;
                require_text("locator.arch", arch)?;
                require_key("locator.entryId", entry_id)?;
                if executable.is_empty() {
                    return Err(LibraryError::Receipt("the native executable is missing".to_owned()));
                }
                for part in executable {
                    require_text("locator.executable", part)?;
                }
            }
        }
        Ok(())
    }
}

pub fn parse_receipt(bytes: &[u8]) -> Result<Receipt, LibraryError> {
    if bytes.len() > RECEIPT_LIMIT {
        return Err(LibraryError::Receipt("the receipt is too large".to_owned()));
    }
    let receipt: Receipt = serde_json::from_slice(bytes)
        .map_err(|error| LibraryError::Receipt(format!("cannot parse the receipt: {error}")))?;
    receipt.validate()?;
    Ok(receipt)
}

pub fn receipt_digest(receipt: &Receipt) -> Result<String, LibraryError> {
    Ok(sha256_hex(receipt_bytes(receipt)?))
}

/// Serialize the receipt exactly as it will be stored on disk and in SQLite.
pub fn receipt_bytes(receipt: &Receipt) -> Result<Vec<u8>, LibraryError> {
    receipt.validate()?;
    serde_json::to_vec(receipt).map_err(|error| LibraryError::Receipt(format!("cannot serialize the receipt: {error}")))
}

fn write_receipt_temp(dir: &Path, bytes: &[u8]) -> Result<PathBuf, LibraryError> {
    let temp = dir.join(format!(".manifest-{}.tmp", &generate_key()[..12]));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(temp)
}

/// Replace the receipt of an installed copy in one step.
pub fn replace_receipt_in(dir: &Path, receipt: &Receipt) -> Result<String, LibraryError> {
    ensure_private_dir(dir)?;
    let bytes = receipt_bytes(receipt)?;
    let temp = write_receipt_temp(dir, &bytes)?;
    if let Err(error) = fs::rename(&temp, dir.join("manifest.json")) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    File::open(dir)?.sync_all()?;
    Ok(sha256_hex(&bytes))
}

/// Write a receipt into an installation directory without replacing an existing one.
pub fn write_receipt_in(dir: &Path, receipt: &Receipt) -> Result<String, LibraryError> {
    ensure_private_dir(dir)?;
    let bytes = receipt_bytes(receipt)?;
    let digest = sha256_hex(&bytes);
    let temp = write_receipt_temp(dir, &bytes)?;

    let target = dir.join("manifest.json");
    let outcome = match fs::hard_link(&temp, &target) {
        Ok(()) => {
            fs::remove_file(&temp)?;
            File::open(dir)?.sync_all()?;
            Ok(digest)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(LibraryError::ReceiptExists),
        Err(error) => Err(error.into()),
    };
    if outcome.is_err() {
        let _ = fs::remove_file(&temp);
    }
    outcome
}

/// Write a receipt into `apps/<installationKey>` without replacing an existing one.
pub fn write_receipt(apps: &Path, receipt: &Receipt) -> Result<String, LibraryError> {
    write_receipt_in(&apps.join(&receipt.installation_key), receipt)
}

/// Read the exact receipt bytes plus the parsed value from an installation directory.
pub fn read_receipt_in(dir: &Path) -> Result<(Vec<u8>, Receipt), LibraryError> {
    let path = dir.join("manifest.json");
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() {
        return Err(LibraryError::UnsafePath);
    }
    if metadata.len() > RECEIPT_LIMIT as u64 {
        return Err(LibraryError::Receipt("the receipt is too large".to_owned()));
    }
    let bytes = fs::read(&path)?;
    let receipt = parse_receipt(&bytes)?;
    Ok((bytes, receipt))
}

pub fn read_receipt(apps: &Path, installation_key: &str) -> Result<Receipt, LibraryError> {
    require_key("installationKey", installation_key)?;
    let path = apps.join(installation_key).join("manifest.json");
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() {
        return Err(LibraryError::UnsafePath);
    }
    if metadata.len() > RECEIPT_LIMIT as u64 {
        return Err(LibraryError::Receipt("the receipt is too large".to_owned()));
    }
    let bytes = fs::read(&path)?;
    let receipt = parse_receipt(&bytes)?;
    if receipt.installation_key != installation_key {
        return Err(LibraryError::Receipt(
            "the receipt belongs to a different installation".to_owned(),
        ));
    }
    Ok(receipt)
}

fn require_key(name: &str, value: &str) -> Result<(), LibraryError> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(LibraryError::Receipt(format!(
            "{name} must be a 32-character lowercase key"
        )));
    }
    Ok(())
}

fn require_hash(name: &str, value: &str) -> Result<(), LibraryError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(LibraryError::Receipt(format!(
            "{name} must be a 64-character lowercase digest"
        )));
    }
    Ok(())
}

fn require_text(name: &str, value: &str) -> Result<(), LibraryError> {
    if value.is_empty() || value.len() > 255 || value.chars().any(char::is_control) {
        return Err(LibraryError::Receipt(format!("{name} is empty or unsafe")));
    }
    Ok(())
}

fn is_safe_relative(value: &str) -> bool {
    if value.is_empty() || value.starts_with('/') || value.contains('\\') || value.chars().any(char::is_control) {
        return false;
    }
    value
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}
