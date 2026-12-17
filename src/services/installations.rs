//! AppImage installation lifecycle: plan, apply, observe, launch and safe removal.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use laravel::db;
use laravel::model::create;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::Installation;
use crate::services::library::{
    DesktopPaths, Receipt, ReceiptExport, ReceiptIdentity, ReceiptOrigin, generate_key, read_receipt_in,
    receipt_digest, sha256_hex, write_receipt_in,
};
use crate::services::operations::{
    Failure, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE, Observation, OperationProvider, Plan,
};
use crate::services::packages::appimage::{self, AppImageError};

pub const PROVIDER: &str = "appimage";
pub const TAR_PROVIDER: &str = "tar";
pub const FLATPAK_PROVIDER: &str = "flatpak";
pub const FLATPAK_PROFILE: &str = "flatpak-user";
pub const PROFILE: &str = "portable";
pub const ENTRY: &str = "payload/app.AppImage";
pub const GENERIC_ICON: &str = "application-x-executable";
const ICON_LIMIT: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    #[serde(default)]
    pub offer_key: Option<String>,
    #[serde(default)]
    pub offer_native_id: Option<String>,
    #[serde(default)]
    pub offer_channel: Option<String>,
    pub image_kind: String,
    pub metadata_source: String,
    pub has_icon: bool,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemovePlan {
    pub installation_key: String,
    #[serde(default)]
    pub operation_key: String,
    #[serde(default = "default_remove_mode")]
    pub mode: String,
    pub revision: i64,
    pub display_name: String,
    pub provider: String,
    pub profile: String,
    pub version: String,
    pub location_label: String,
    pub retained_data_label: String,
    pub exports: Vec<String>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckPlan {
    pub installation_key: String,
    pub revision: i64,
    pub display_name: String,
    pub provider: String,
    pub profile: String,
    pub status: String,
    pub problem_code: Option<String>,
    pub missing_exports: Vec<String>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TarPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    #[serde(default)]
    pub offer_key: Option<String>,
    #[serde(default)]
    pub offer_native_id: Option<String>,
    #[serde(default)]
    pub offer_channel: Option<String>,
    pub compression: String,
    pub wrapper: Option<String>,
    pub entry: Option<String>,
    pub working_dir: Option<String>,
    pub choices: Vec<String>,
    pub entry_count: u64,
    pub expanded_bytes: u64,
    pub inventory_digest: String,
    pub has_icon: bool,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFailure {
    pub code: &'static str,
    pub message: String,
}

impl PlanFailure {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

async fn blocking_plan<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PlanFailure> + Send + 'static,
) -> Result<T, PlanFailure> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| PlanFailure::new("storage_failed", error.to_string()))?
}

/// Inspect the staged bytes and build the exact install review.
pub async fn plan_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<InstallPlan, PlanFailure> {
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged file reference is missing"))?;
    require_key(intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged file reference is invalid"))?;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;

    let source_sha256 = crate::services::library::sha256_file(&staged)
        .map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
    if let Some(expected) = &intent.source_sha256
        && expected != &source_sha256
    {
        return Err(PlanFailure::new(
            "input_changed",
            "the staged file changed since it was inspected",
        ));
    }
    let info = appimage::inspect(&staged).map_err(image_failure)?;
    if !appimage::filesystem_allows_exec(&paths.apps) {
        return Err(PlanFailure::new(
            "noexec_filesystem",
            "the application directory does not allow executables",
        ));
    }

    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "AppImage".to_owned());
    let display_name = info
        .metadata
        .name
        .clone()
        .unwrap_or_else(|| fallback_name(&source_label));
    let native_id = info
        .metadata
        .native_id
        .clone()
        .unwrap_or_else(|| format!("local.{}", &source_sha256[..16]));
    let ownership_key = ownership_key(&native_id, &info.arch);

    if let Some(existing) = Installation::query()
        .filter(Installation::ownership_key.eq(&ownership_key))
        .filter(Installation::state.ne("removed"))
        .first()
        .await
        .map_err(database_failure)?
    {
        return Err(PlanFailure::new(
            "already_installed",
            format!("{} is already installed", existing.display_name),
        ));
    }
    if paths.app_dir(&installation_key).exists() {
        return Err(PlanFailure::new(
            "already_installed",
            "the reserved installation directory already exists",
        ));
    }

    let mut warnings = vec![
        "An installed AppImage is a native user program, not a sandbox. It runs with your user account.".to_owned(),
    ];
    if !appimage::fuse_available(Path::new(appimage::FUSE_DEVICE)) {
        warnings.push("FUSE is not available on this machine, so the image cannot start yet.".to_owned());
    }

    Ok(InstallPlan {
        installation_key: installation_key.clone(),
        operation_key: operation_key.to_owned(),
        intake_key: intake_key.to_owned(),
        provider: PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id,
        version: info.metadata.version.clone().unwrap_or_else(|| "unknown".to_owned()),
        arch: info.arch.clone(),
        channel: "local".to_owned(),
        display_name,
        source_label,
        source_sha256,
        source_size: info.size,
        source_key: intent.source_key.clone(),
        source_revision: intent.source_revision,
        offer_key: intent.offer_key.clone(),
        offer_native_id: intent.offer_native_id.clone(),
        offer_channel: intent.offer_channel.clone(),
        image_kind: info.kind.as_str().to_owned(),
        metadata_source: info.metadata_source.to_owned(),
        has_icon: info.icon.is_some(),
        location_label: format!("apps/{installation_key}/"),
        effects: vec![
            format!("Copy the AppImage to apps/{installation_key}/payload/app.AppImage"),
            "Add a private launcher and a desktop menu entry".to_owned(),
            "Keep your original file unchanged".to_owned(),
        ],
        warnings,
    })
}

/// Inspect a staged tar archive and build its install or entry-choice plan.
pub async fn plan_tar_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
    selected: Option<&str>,
) -> Result<TarPlan, PlanFailure> {
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged file reference is missing"))?;
    require_key(intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged file reference is invalid"))?;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    if let Some(failure) = tar_family_refusal(&staged, intent.source_name.as_deref().unwrap_or("archive")) {
        return Err(failure);
    }
    let source_sha256 = crate::services::library::sha256_file(&staged)
        .map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
    if let Some(expected) = &intent.source_sha256
        && expected != &source_sha256
    {
        return Err(PlanFailure::new(
            "input_changed",
            "the staged archive changed since it was inspected",
        ));
    }
    let inspect_path = staged.clone();
    let preview = blocking_plan(move || {
        crate::services::packages::archive::inspect(&inspect_path)
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if preview.entry.is_none() && preview.choices.is_empty() {
        return Err(PlanFailure::new(
            "no_entrypoint",
            "the archive has no compatible executable entry",
        ));
    }
    let entry = match selected {
        Some(selected) => {
            if !preview.choices.iter().any(|choice| choice == selected) && preview.entry.as_deref() != Some(selected) {
                return Err(PlanFailure::new(
                    "invalid_choice",
                    "the selected entry is not in this plan",
                ));
            }
            Some(selected.to_owned())
        }
        None => preview.entry.clone(),
    };
    if !crate::services::packages::appimage::filesystem_allows_exec(&paths.apps) {
        return Err(PlanFailure::new(
            "noexec_filesystem",
            "the application directory does not allow executables",
        ));
    }

    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "archive".to_owned());
    let display_name = preview
        .metadata
        .name
        .clone()
        .unwrap_or_else(|| fallback_name(&source_label));
    let native_id = preview
        .metadata
        .native_id
        .clone()
        .unwrap_or_else(|| format!("local.{}", &source_sha256[..16]));
    let arch = host_arch().to_owned();
    let ownership_key = ownership_key(&native_id, &arch);
    if let Some(existing) = Installation::query()
        .filter(Installation::ownership_key.eq(&ownership_key))
        .filter(Installation::state.ne("removed"))
        .first()
        .await
        .map_err(database_failure)?
    {
        return Err(PlanFailure::new(
            "already_installed",
            format!("{} is already installed", existing.display_name),
        ));
    }
    if paths.app_dir(&installation_key).exists() {
        return Err(PlanFailure::new(
            "already_installed",
            "the reserved installation directory already exists",
        ));
    }

    let work = paths.staging_root(intake_key).join("work");
    fs::create_dir_all(&work).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    set_mode(&work, 0o700).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let inventory_bytes = preview
        .inventory
        .to_json()
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    write_plan_file(&work.join("inventory.json"), &inventory_bytes)?;
    if let Some(icon) = &preview.metadata.icon {
        write_plan_file(&work.join("icon.png"), icon)?;
    }
    let inventory_digest = preview.inventory.digest();
    let working_dir = entry.as_ref().map(|entry| {
        let parent = entry.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        if parent.is_empty() {
            "payload".to_owned()
        } else {
            format!("payload/{parent}")
        }
    });
    let mut warnings =
        vec!["Extracted application files run natively with your user account, not in a sandbox.".to_owned()];
    if preview.wrapper.is_some() {
        warnings.push("One common top-level directory is treated as the application root.".to_owned());
    }
    let effects = vec![
        format!("Extract the archive into apps/{installation_key}/payload/"),
        if entry.is_some() {
            "Use the selected executable as the launch entry".to_owned()
        } else {
            "Choose one executable before installing".to_owned()
        },
        "Add a private launcher and a desktop menu entry".to_owned(),
        "Keep your original archive unchanged".to_owned(),
    ];

    Ok(TarPlan {
        installation_key: installation_key.clone(),
        operation_key: operation_key.to_owned(),
        intake_key: intake_key.to_owned(),
        provider: TAR_PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id,
        version: preview.metadata.version.clone().unwrap_or_else(|| "unknown".to_owned()),
        arch,
        channel: "local".to_owned(),
        display_name,
        source_label,
        source_sha256,
        source_size: fs::metadata(&staged).map(|metadata| metadata.len()).unwrap_or(0),
        source_key: intent.source_key.clone(),
        source_revision: intent.source_revision,
        offer_key: intent.offer_key.clone(),
        offer_native_id: intent.offer_native_id.clone(),
        offer_channel: intent.offer_channel.clone(),
        compression: preview.compression.as_str().to_owned(),
        wrapper: preview.wrapper.clone(),
        entry,
        working_dir,
        choices: preview.choices.clone(),
        entry_count: preview.inventory.paths.len() as u64,
        expanded_bytes: preview.total_bytes,
        inventory_digest,
        has_icon: preview.metadata.icon.is_some(),
        location_label: format!("apps/{installation_key}/"),
        effects,
        warnings,
    })
}

fn write_plan_file(path: &Path, bytes: &[u8]) -> Result<(), PlanFailure> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let mut file = options
        .open(path)
        .map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    file.write_all(bytes)
        .map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    file.sync_all()
        .map_err(|error| PlanFailure::new("storage", error.to_string()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    #[serde(default)]
    pub mode: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<String>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct DebSourceConfig {
    profile: String,
    base_url: String,
    suite: String,
    components: Vec<String>,
    architectures: Vec<String>,
    key_id: String,
    public_key: String,
    source_key: String,
    source_revision: i64,
    official: bool,
}

async fn deb_source(intent: &Intent) -> Result<Option<DebSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Debian source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Debian source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Debian source changed; refresh the catalog",
        ));
    }
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    let base_url = config
        .get("base_url")
        .and_then(|value| value.as_str())
        .ok_or_else(|| PlanFailure::new("invalid_source", "the Debian source URL is missing"))?
        .to_owned();
    let options = config.get("options").cloned().unwrap_or_default();
    let components = options
        .get("components")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let architectures = options
        .get("architectures")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(DebSourceConfig {
        profile: source.profile,
        base_url,
        suite: options
            .get("suite")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        components,
        architectures,
        key_id: verification
            .get("key_id")
            .and_then(|value| value.as_str())
            .unwrap_or("debian-archive")
            .to_owned(),
        public_key: verification
            .get("public_key")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        source_key: source.public_key,
        source_revision: source.revision,
        official: false,
    }))
}

async fn deb_plan_source(
    intent: &Intent,
    profile: &crate::services::packages::guest::GuestProfile,
) -> Result<Option<DebSourceConfig>, PlanFailure> {
    if let Some(source) = deb_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::apt_source(profile)
    {
        return Ok(Some(DebSourceConfig {
            profile: normalized.profile,
            base_url: normalized.base_url,
            suite: normalized.suite,
            components: normalized.components,
            architectures: normalized.architectures,
            key_id: normalized.key_id,
            public_key: normalized.public_key,
            source_key: String::new(),
            source_revision: 0,
            official: true,
        }));
    }
    Ok(None)
}

fn prepare_deb_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&DebSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.deb");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        crate::services::packages::apt::prepare_guest_source(
            &root,
            &crate::services::packages::apt::GuestSource {
                key_id: &source.key_id,
                base_url: &source.base_url,
                suite: &source.suite,
                components: &source.components,
                architectures: &source.architectures,
                public_key: &source.public_key,
            },
        )
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        crate::services::packages::apt::prepare_offline_scratch(&root)
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

fn deb_entry(
    package: &str,
    payload: &crate::services::packages::apt::DebPayload,
) -> Option<(String, Vec<String>, String)> {
    if let (Some(entry), Some(command)) = (payload.desktop_entry.as_ref(), payload.entry_command.as_ref())
        && !command.is_empty()
    {
        let executable = if command[0].starts_with('/') {
            command[0].clone()
        } else {
            payload
                .files
                .iter()
                .find(|path| path.ends_with(&format!("/{}", command[0])))
                .map(|path| format!("/{path}"))
                .or_else(|| Some(format!("/usr/bin/{}", command[0])))
                .unwrap_or_else(|| command[0].clone())
        };
        let mut command = command.clone();
        command[0] = executable.clone();
        return Some((
            entry.clone(),
            command,
            payload.display_name.clone().unwrap_or_else(|| package.to_owned()),
        ));
    }
    let executable = payload
        .files
        .iter()
        .find(|path| path == &&format!("usr/bin/{package}") || path.ends_with(&format!("/{package}")))
        .map(|path| format!("/{path}"))?;
    Some((executable.clone(), vec![executable], package.to_owned()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebTargetChoice {
    pub id: String,
    pub revision: String,
    pub family: String,
    pub release: String,
    pub suite: String,
    pub profile: String,
    pub profile_digest: String,
    pub guest_arch: String,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub resolved: Vec<String>,
    pub viable: bool,
    pub reason: Option<String>,
}

pub enum DebPlanOutcome {
    Ready(Box<DebInstallPlan>),
    Choice {
        marker: String,
        targets: Vec<DebTargetChoice>,
    },
}

async fn deb_candidates(
    paths: &DesktopPaths,
    intent: &Intent,
    operation_key: &str,
    package: &crate::services::packages::apt::DebPackage,
) -> Result<Vec<DebTargetChoice>, PlanFailure> {
    use crate::services::packages::{apt, guest};
    let source = deb_source(intent).await?;
    let profiles: Vec<&'static guest::GuestProfile> = match source.as_ref() {
        Some(source) => vec![
            apt::profile_for(&source.profile)
                .ok_or_else(|| PlanFailure::new("unsupported_source", "the source profile is not pinned"))?,
        ],
        None if intent.source_key.is_none() && intent.offer_key.is_none() => vec![
            apt::profile_for("ubuntu")
                .ok_or_else(|| PlanFailure::new("unsupported_source", "the Ubuntu profile is not pinned"))?,
        ],
        None => apt::profiles().to_vec(),
    };
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Debian package is missing"))?;
    let mut candidates = Vec::new();
    for profile in profiles {
        let plan_source = deb_plan_source(intent, profile).await?;
        let (_, mounts) = prepare_deb_mounts(paths, intake_key, plan_source.as_ref())?;
        let suite = source
            .as_ref()
            .map(|source| source.suite.clone())
            .or_else(|| profile.apt_suite.clone())
            .unwrap_or_default();
        let components = source
            .as_ref()
            .map(|source| source.components.clone())
            .unwrap_or_else(|| vec!["main".to_owned()]);
        let architectures = source
            .as_ref()
            .map(|source| source.architectures.clone())
            .unwrap_or_else(|| vec![profile.guest_arch.clone()]);
        let target = apt::target_from_parts(profile, &suite, &components, &architectures);
        let mut candidate = DebTargetChoice {
            id: target.id.clone(),
            revision: target.revision(),
            family: target.family.clone(),
            release: target.release.clone(),
            suite: target.suite.clone(),
            profile: target.profile.clone(),
            profile_digest: target.profile_digest.clone(),
            guest_arch: target.guest_arch.clone(),
            runtime_reference: target.test_image_reference.clone(),
            runtime_digest: target.test_image_digest.clone(),
            resolved: Vec::new(),
            viable: false,
            reason: None,
        };
        if package.architecture != "all" && package.architecture != profile.guest_arch {
            candidate.reason = Some("incompatible_arch".to_owned());
            candidates.push(candidate);
            continue;
        }
        let runtime = match guest::ensure_runtime_image(profile).await {
            Ok(runtime) => runtime,
            Err(error) => {
                candidate.reason = Some(error.code.to_owned());
                candidates.push(candidate);
                continue;
            }
        };
        candidate.runtime_reference = runtime.reference.clone();
        candidate.runtime_digest = runtime.id.clone();
        let simulated = apt::simulate_staged(&apt::AptSimulationRequest {
            profile,
            image_id: &runtime.id,
            operation_key,
            installation_key: intent.installation_key.as_deref().unwrap_or("target-probe"),
            mounts: &mounts,
            artifact_path: "/home/ubuntu/aio/payload.deb",
            update_sources: plan_source.is_some(),
            host_network: plan_source.is_some(),
        })
        .await;
        match simulated {
            Ok(plan) if !plan.remove.is_empty() => {
                candidate.reason = Some("unapproved_transaction".to_owned());
            }
            Ok(plan) if !plan.install.iter().any(|item| item == &package.package) => {
                candidate.reason = Some("resolve_mismatch".to_owned());
            }
            Ok(plan) => {
                candidate.resolved = plan.install;
                candidate.viable = true;
            }
            Err(error) => candidate.reason = Some(error.code.to_owned()),
        }
        candidates.push(candidate);
    }
    Ok(candidates)
}

pub async fn plan_deb_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<DebPlanOutcome, PlanFailure> {
    use crate::services::packages::{apt, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Debian package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let known_sha = intent.source_sha256.clone();
    let package = blocking_plan(move || {
        apt::inspect_with_sha256(&inspect_path, known_sha.as_deref())
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(manager) = crate::services::packages::host::detect()
        && matches!(manager, crate::services::packages::host::HostManager::Apt { .. })
        && manager.accepts_arch(&package.architecture)
    {
        let payload_path = paths.staging_root(&intake_key).join("payload.deb");
        link_or_copy(&staged, &payload_path).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let entry_id = String::new();
        let executable: Vec<String> = Vec::new();
        let display_name = package.package.clone();
        let scratch = paths.staging_root(&intake_key).join("native");
        fs::create_dir_all(&scratch).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let native = crate::services::packages::host::resolve(
            &manager,
            &payload_path,
            &package.package,
            &package.version,
            &package.architecture,
            &scratch,
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host APT package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local Debian package".to_owned());
        return Ok(DebPlanOutcome::Ready(Box::new(DebInstallPlan {
            installation_key,
            operation_key: operation_key.to_owned(),
            intake_key,
            mode: "native".to_owned(),
            provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
            profile: manager.profile(),
            target_id: target_id.clone(),
            target_revision: "host".to_owned(),
            native_id: package.package.clone(),
            version: package.version.clone(),
            arch: package.architecture.clone(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.size,
            trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            declared_dependencies: package
                .pre_depends
                .iter()
                .chain(package.depends.iter())
                .cloned()
                .collect(),
            resolved: native.resolved,
            installed_bytes: native.installed_bytes,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host APT package · {}", package.package),
            effects: vec![
                format!(
                    "Install {} {} with the host APT package manager",
                    package.package, package.version
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed version with dpkg-query before publishing".to_owned(),
            ],
            warnings,
        })));
    }
    let inspect_path = staged.clone();
    let package_name = package.package.clone();
    let payload = blocking_plan(move || {
        apt::inspect_payload_for(&inspect_path, &package_name)
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    let (entry_id, executable, display_name) = deb_entry(&package.package, &payload)
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let candidates = deb_candidates(paths, intent, operation_key, &package).await?;
    let viable: Vec<DebTargetChoice> = candidates.iter().filter(|item| item.viable).cloned().collect();
    if viable.is_empty() {
        let reasons: Vec<String> = candidates
            .iter()
            .map(|item| {
                format!(
                    "{}: {}",
                    item.id,
                    item.reason.as_deref().unwrap_or("no compatible target")
                )
            })
            .collect();
        let code = if candidates
            .iter()
            .all(|item| item.reason.as_deref() == Some("incompatible_arch"))
        {
            "incompatible_arch"
        } else {
            "no_compatible_target"
        };
        return Err(PlanFailure::new(
            code,
            format!("no APT target can install this package ({})", reasons.join("; ")),
        ));
    }
    let selected = match intent.target.as_deref() {
        Some(selected) => {
            let chosen = viable
                .iter()
                .find(|item| item.revision == selected)
                .or_else(|| candidates.iter().find(|item| item.revision == selected))
                .ok_or_else(|| {
                    PlanFailure::new(
                        "wrong_target",
                        "the chosen target does not match a pinned Debian or Ubuntu profile",
                    )
                })?;
            if !chosen.viable {
                return Err(PlanFailure::new(
                    "wrong_target",
                    format!(
                        "the chosen target is not viable: {}",
                        chosen.reason.as_deref().unwrap_or("unknown reason")
                    ),
                ));
            }
            chosen.clone()
        }
        None if viable.len() > 1 => {
            return Ok(DebPlanOutcome::Choice {
                marker: display_name,
                targets: viable,
            });
        }
        None => viable[0].clone(),
    };
    let profile = guest::profile_by_id(&selected.profile)
        .ok_or_else(|| PlanFailure::new("profile_changed", "the chosen guest profile is no longer pinned"))?;
    let source = deb_plan_source(intent, profile).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let source_label = if official {
        format!("Official {} repositories", profile.family)
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local Debian package".to_owned())
    };
    let trust = if official {
        "official_repository"
    } else if source.is_some() {
        apt::TRUST_SIGNED_SUITE
    } else {
        apt::TRUST_LOCAL
    };
    let mut warnings = vec!["The shared base layers and user data are kept on removal.".to_owned()];
    if candidates.len() > 1 {
        let others: Vec<String> = candidates
            .iter()
            .filter(|item| item.revision != selected.revision)
            .map(|item| item.id.clone())
            .collect();
        warnings.push(if intent.target.is_some() {
            format!(
                "The {} target was selected in review; {} was not used.",
                selected.id,
                others.join(", ")
            )
        } else {
            format!(
                "Only the {} target is compatible with this package; {} is not viable.",
                selected.id,
                others.join(", ")
            )
        });
    }
    Ok(DebPlanOutcome::Ready(Box::new(DebInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: selected.id.clone(),
        target_revision: selected.revision.clone(),
        native_id: package.package.clone(),
        version: package.version.clone(),
        arch: package.architecture.clone(),
        channel: selected.id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.size,
        trust: trust.to_owned(),
        source_key: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_key.clone())
        },
        source_revision: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_revision)
        },
        offer_key: intent.offer_key.clone(),
        declared_dependencies: package
            .pre_depends
            .iter()
            .chain(package.depends.iter())
            .cloned()
            .collect(),
        resolved: selected.resolved.clone(),
        installed_bytes: package.installed_size.unwrap_or(0) * 1024,
        entry_id,
        executable,
        runtime_reference: selected.runtime_reference.clone(),
        runtime_digest: selected.runtime_digest.clone(),
        location_label: format!("guest image · {}", selected.id),
        effects: vec![
            "Resolve the exact package and its declared dependencies in a disposable guest".to_owned(),
            "Apply the approved transaction and publish one derived image".to_owned(),
            "Read the installed identity back with dpkg-query before publishing".to_owned(),
        ],
        warnings,
    })))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RpmInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    #[serde(default)]
    pub mode: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub nevra: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<String>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PacmanInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    #[serde(default)]
    pub mode: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub package_name: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub metadata_trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<crate::services::packages::pacman::PacmanTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub recipe: Option<RecipeProvenance>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub package_name: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub metadata_trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<crate::services::packages::apk::ApkTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XbpsInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub package_name: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub metadata_trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<crate::services::packages::xbps::XbpsTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub build: String,
    pub package_name: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub metadata_trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub scripts: Vec<crate::services::packages::slackware::SlackScript>,
    pub interpreter: Option<String>,
    pub files: Vec<String>,
    pub resolved: Vec<crate::services::packages::slackware::SlackTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeProvenance {
    pub pkgbase: String,
    pub version: String,
    pub graph_digest: String,
    pub snapshot_sha256: String,
    pub output_sha256: String,
    pub build_seconds_millis: u64,
    pub peak_memory_bytes: Option<u64>,
    pub builder_image: String,
    pub builder_digest: String,
    pub source_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipePlan {
    pub installation_key: String,
    pub operation_key: String,
    pub recipe_key: Option<String>,
    pub intake_key: Option<String>,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub generation: Option<String>,
    pub pkgbase: String,
    pub version: String,
    pub outputs: Vec<String>,
    pub selected_output: Option<String>,
    pub arch: String,
    pub maintainer: String,
    pub status: String,
    pub files: Vec<crate::services::packages::aur::RecipeFile>,
    pub sources: Vec<crate::services::packages::aur::RecipeSource>,
    pub depends: Vec<String>,
    pub makedepends: Vec<String>,
    pub checkdepends: Vec<String>,
    pub official_dependencies: Vec<String>,
    pub aur_dependencies: Vec<String>,
    pub snapshot_sha256: String,
    pub graph_digest: String,
    pub builder_image: String,
    pub builder_digest: String,
    pub memory_limit_mb: u64,
    pub cpus: u32,
    pub pids_limit: u32,
    pub build_timeout_seconds: u64,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct PacmanSourceConfig {
    profile: String,
    base_url: String,
    repo_id: String,
    architectures: Vec<String>,
    release: String,
    key_id: String,
    public_key: String,
    pacman_conf: String,
    fingerprint: String,
    endpoint_key: String,
    cache_key: String,
    config_json: String,
    verification_json: String,
    key_path: String,
    trust: String,
    metadata_trust: String,
    source_key: String,
    source_revision: i64,
    official: bool,
}

fn pacman_config_from_normalized(
    normalized: crate::services::packages::pacman::NormalizedPacmanSource,
    source_key: String,
    source_revision: i64,
) -> PacmanSourceConfig {
    PacmanSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        release: normalized.release,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        pacman_conf: normalized.pacman_conf,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key,
        source_revision,
        official: normalized.official,
    }
}

async fn pacman_source(intent: &Intent) -> Result<Option<PacmanSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Arch source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Arch source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Arch source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::normalize(&crate::services::sources::definition_from_row(&source))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let normalized = crate::services::sources::pacman_definition(&definition);
    Ok(Some(PacmanSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        release: normalized.release,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        pacman_conf: normalized.pacman_conf,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
        official: false,
    }))
}

async fn pacman_plan_source(intent: &Intent) -> Result<Option<PacmanSourceConfig>, PlanFailure> {
    if let Some(source) = pacman_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::pacman_source()
    {
        return Ok(Some(pacman_config_from_normalized(normalized, String::new(), 0)));
    }
    Ok(None)
}

fn prepare_pacman_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&PacmanSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::pacman;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.pkg.tar.zst");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let staged_signature = paths.staging_root(intake_key).join("input.sig");
    if staged_signature.exists() {
        let signature = root.join("payload.pkg.tar.zst.sig");
        link_or_copy(&staged_signature, &signature).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    }
    if let Some(source) = source {
        let normalized = pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: source.official,
        };
        pacman::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        pacman::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_pacman_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<PacmanInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, pacman};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Arch package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package = blocking_plan(move || {
        pacman::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(manager) = crate::services::packages::host::detect()
        && matches!(manager, crate::services::packages::host::HostManager::Pacman)
        && manager.accepts_arch(&package.arch)
    {
        let (entry_id, executable, display_name) = package
            .desktop_entry
            .clone()
            .zip(package.entry_command.clone())
            .map(|(entry, command)| {
                let executable = if command[0].starts_with('/') {
                    command[0].clone()
                } else {
                    package
                        .files
                        .iter()
                        .find(|path| path.ends_with(&format!("/{}", command[0])))
                        .cloned()
                        .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
                };
                let mut command = command;
                command[0] = executable.clone();
                (
                    entry,
                    command,
                    package.display_name.clone().unwrap_or_else(|| package.name.clone()),
                )
            })
            .or_else(|| {
                package
                    .files
                    .iter()
                    .find(|path| *path == &format!("/usr/bin/{}", package.name))
                    .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
            })
            .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
        let payload_path = paths.staging_root(&intake_key).join("payload.pkg.tar.zst");
        link_or_copy(&staged, &payload_path).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let scratch = paths.staging_root(&intake_key).join("native");
        fs::create_dir_all(&scratch).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let native = crate::services::packages::host::resolve(
            &manager,
            &payload_path,
            &package.name,
            &package.full_version(),
            &package.arch,
            &scratch,
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let resolved: Vec<pacman::PacmanTarget> = native
            .resolved
            .iter()
            .filter_map(|item| {
                let (name, version) = item.split_once(' ')?;
                Some(pacman::PacmanTarget {
                    name: name.to_owned(),
                    version: version.to_owned(),
                    filename: format!("{name}-{version}"),
                    repo: "host".to_owned(),
                })
            })
            .collect();
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host pacman package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local Arch package".to_owned());
        return Ok(PacmanInstallPlan {
            installation_key,
            operation_key: operation_key.to_owned(),
            intake_key,
            mode: "native".to_owned(),
            provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
            profile: manager.profile(),
            target_id: target_id.clone(),
            target_revision: "host".to_owned(),
            native_id: package.name.clone(),
            version: package.full_version(),
            arch: package.arch.clone(),
            package_name: package.package_name(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.compressed_size,
            trust: "host_repository".to_owned(),
            metadata_trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            offer_generation: None,
            declared_dependencies: package.depends.clone(),
            resolved,
            installed_bytes: package.installed_size,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host pacman package · {}", package.name),
            snapshot: "host".to_owned(),
            snapshot_digest: String::new(),
            recipe: None,
            effects: vec![
                format!(
                    "Install {} {} with the host pacman package manager",
                    package.name,
                    package.full_version()
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed version with pacman before publishing".to_owned(),
            ],
            warnings,
        });
    }
    let profile = guest::arch_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Arch target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = pacman_plan_source(intent).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let (snapshot, offers) = if let Some(source) = source.as_ref()
        && !source.official
    {
        let normalized = pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: false,
        };
        let snapshot = pacman::fetch_snapshot(&normalized)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.full_version() == package.full_version())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_snapshot",
                    "the reviewed Arch package is no longer in the signed repository snapshot",
                )
            })?;
        if offer.arch != package.arch || offer.sha256 != package.sha256 {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the reviewed Arch package no longer matches the signed snapshot",
            ));
        }
        let signature_path = paths.staging_root(&intake_key).join("input.sig");
        let signature = fs::read(&signature_path)
            .map_err(|_| PlanFailure::new("signature_missing", "the Arch package signature is missing"))?;
        let package_bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        pacman::verify_detached(
            &source.public_key,
            &signature,
            &package_bytes,
            &pacman::scratch_dir().join("plan"),
            (source.trust == pacman::TRUST_OFFICIAL)
                .then_some(guest::arch_profile().native_key_fingerprints.as_slice()),
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        (Some(snapshot), true)
    } else {
        (None, false)
    };
    let (_, mounts) = prepare_pacman_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = (!offers).then_some("/home/ubuntu/aio/payload.pkg.tar.zst");
    let normalized = source.as_ref().map(|source| pacman::NormalizedPacmanSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        release: source.release.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        pacman_conf: source.pacman_conf.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
        official: source.official,
    });
    let snapshot_digest = snapshot.as_ref().map(|snapshot| snapshot.digest.clone());
    let plan = pacman::resolve_transaction(&pacman::PacmanResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        offers: snapshot
            .as_ref()
            .map(|snapshot| snapshot.offers.as_slice())
            .unwrap_or_default(),
        expected_snapshot: snapshot_digest.as_deref(),
        package: &package.name,
        version: &package.full_version(),
        local_path,
        local_conflicts: &package.conflicts,
        local_replaces: &package.replaces,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the pacman resolver requested a non-install action",
        ));
    }
    let snapshot_digest = snapshot_digest.unwrap_or_else(|| plan.snapshot_digest.clone());
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let source_label = if official {
        "Official Arch repositories".to_owned()
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local Arch package".to_owned())
    };
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| pacman::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| pacman::METADATA_LOCAL.to_owned());
    let target_id = pacman::target_id();
    Ok(PacmanInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: pacman::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        package_name: package.package_name(),
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.compressed_size,
        trust,
        metadata_trust,
        source_key: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_key.clone())
        },
        source_revision: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_revision)
        },
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.depends.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size,
        entry_id,
        executable,
        runtime_reference: profile.test_image_reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        snapshot: if snapshot_digest.is_empty() {
            "local".to_owned()
        } else {
            snapshot_digest[..16].to_owned()
        },
        snapshot_digest,
        recipe: None,
        effects: if official {
            vec![
                "Resolve missing dependencies from the official Arch repositories with the pinned Arch keyring"
                    .to_owned(),
                "Verify downloaded package signatures and apply the approved transaction".to_owned(),
                "Read the installed pacman database and file ownership back before publishing".to_owned(),
            ]
        } else {
            vec![
                "Verify the signed Arch sync database and exact package checksum".to_owned(),
                "Resolve and apply the exact pacman transaction against one coherent snapshot".to_owned(),
                "Read the installed pacman database and file ownership back before publishing".to_owned(),
            ]
        },
        warnings: vec![
            "Arch is rolling: a changed sync database requires a new review, never a partial upgrade.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

async fn aur_source(
    intent: &Intent,
) -> Result<Option<(crate::services::packages::aur::NormalizedAurSource, String, i64)>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the AUR source no longer exists"))?;
    if source.kind != crate::services::sources::KIND_AUR || !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the AUR source is unavailable"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new("stale", "the AUR source changed; refresh the recipes"));
    }
    let definition = crate::services::sources::normalize(&crate::services::sources::definition_from_row(&source))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let normalized = crate::services::sources::aur_definition(&definition);
    Ok(Some((normalized, source.public_key, source.revision)))
}

async fn load_recipe_snapshot(
    paths: &DesktopPaths,
    intent: &Intent,
) -> Result<
    (
        crate::services::packages::aur::RecipeSnapshot,
        Option<crate::services::packages::aur::AurRecipeEntry>,
        Option<String>,
        Option<i64>,
        crate::services::packages::aur::AurIndex,
    ),
    PlanFailure,
> {
    use crate::services::packages::aur;
    if let Some(intake_key) = intent.intake_key.as_deref() {
        let staged = paths.staging_root(intake_key).join("input");
        verify_staged_file(&staged)?;
        let metadata = fs::metadata(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        if metadata.len() > 8 * 1024 * 1024 {
            return Err(PlanFailure::new("invalid_snapshot", "the AUR snapshot is too large"));
        }
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        let recipe = aur::inspect_snapshot(&bytes, intent.source_sha256.as_deref())
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        return Ok((
            recipe,
            None,
            None,
            None,
            aur::AurIndex {
                entries: Vec::new(),
                digest: String::new(),
                snapshot: String::new(),
            },
        ));
    }
    let recipe_key = intent
        .recipe_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the recipe source is missing"))?;
    let generation = intent
        .generation
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the recipe generation is missing"))?;
    let row = crate::services::catalog::visible_recipe(recipe_key, generation)
        .await
        .map_err(|error| PlanFailure::new("database", error.to_string()))?
        .ok_or_else(|| PlanFailure::new("unknown_recipe", "the recipe is no longer current"))?;
    if intent.source_revision != Some(row.source_revision) {
        return Err(PlanFailure::new("stale", "the AUR source changed; refresh the recipes"));
    }
    let (source, source_key, source_revision) = aur_source(intent)
        .await?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the AUR source is missing"))?;
    let index = aur::sync_index(&source)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let entry = index
        .entries
        .iter()
        .find(|entry| entry.pkgbase == row.pkgbase && entry.version == row.version)
        .cloned()
        .ok_or_else(|| PlanFailure::new("stale", "the AUR recipe is no longer in the metadata index"))?;
    let bytes = aur::fetch_snapshot(&source, &entry)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let recipe = aur::inspect_snapshot(&bytes, Some(&entry.snapshot_sha256))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if recipe.pkgbase != entry.pkgbase
        || recipe.version != entry.version
        || recipe.outputs != entry.outputs
        || recipe.depends != entry.depends
        || recipe.makedepends != entry.makedepends
        || recipe.checkdepends != entry.checkdepends
    {
        return Err(PlanFailure::new(
            "recipe_changed",
            "the AUR snapshot no longer matches its published metadata",
        ));
    }
    Ok((recipe, Some(entry), Some(source_key), Some(source_revision), index))
}

async fn recipe_slot_conflict(outputs: &[String]) -> Result<(), PlanFailure> {
    for output in outputs {
        if let Some(installation) = Installation::query()
            .filter(Installation::native_id.eq(output))
            .filter(Installation::state.ne("removed"))
            .first()
            .await
            .map_err(database_failure)?
        {
            return Err(PlanFailure::new(
                "slot_in_use",
                format!(
                    "the pacman slot for {output} is already owned by {}",
                    installation.display_name
                ),
            ));
        }
    }
    Ok(())
}

pub async fn plan_recipe_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<RecipePlan, PlanFailure> {
    use crate::services::packages::aur;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let (recipe, entry, source_key, source_revision, index) = load_recipe_snapshot(paths, intent).await?;
    let status = entry
        .as_ref()
        .map(|entry| entry.status.clone())
        .unwrap_or_else(|| "active".to_owned());
    if status != "active" {
        return Err(PlanFailure::new("recipe_inactive", "this AUR recipe is not active"));
    }
    if !recipe.arch.iter().any(|arch| arch == "x86_64" || arch == "any") {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "the AUR recipe does not target x86_64 or any",
        ));
    }
    if let Some(cycle) = aur::dependency_cycle(&index.entries, &recipe.pkgbase) {
        return Err(PlanFailure::new(
            "dependency_cycle",
            format!("the AUR dependency graph is cyclic: {}", cycle.join(" -> ")),
        ));
    }
    let target = crate::services::packages::pacman::profile();
    let aur_dependencies = if index.entries.is_empty() {
        Vec::new()
    } else {
        aur::aur_dependencies(&index.entries, entry.as_ref().expect("catalog entries have metadata"))
    };
    if !aur_dependencies.is_empty() {
        let installed = aur::installed_names(&target.verified_test_image_digest)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let missing: Vec<String> = aur_dependencies
            .into_iter()
            .filter(|name| !installed.contains(name))
            .collect();
        if !missing.is_empty() {
            return Err(PlanFailure::new(
                "unsupported_dependency",
                format!(
                    "recursive AUR-only dependencies are not built silently: {}",
                    missing.join(", ")
                ),
            ));
        }
    }
    let builder = aur::verify_builder()
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    aur::check_dependencies(&target.verified_test_image_digest, "Arch runtime", &recipe.depends)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let build_dependencies: Vec<String> = recipe
        .makedepends
        .iter()
        .chain(recipe.checkdepends.iter())
        .cloned()
        .collect();
    aur::check_dependencies(&builder.id, "disposable builder", &build_dependencies)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    recipe_slot_conflict(&recipe.outputs).await?;
    let selected_output = intent
        .choice
        .clone()
        .or_else(|| (recipe.outputs.len() == 1).then(|| recipe.outputs[0].clone()));
    if let Some(output) = selected_output.as_deref()
        && recipe.selected_output(output).is_none()
    {
        return Err(PlanFailure::new(
            "invalid_choice",
            "the selected AUR output is not in the reviewed recipe",
        ));
    }
    let maintainer = entry.as_ref().map(|entry| entry.maintainer.clone()).unwrap_or_default();
    let display = selected_output.clone().unwrap_or_else(|| recipe.pkgbase.clone());
    Ok(RecipePlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        recipe_key: intent.recipe_key.clone(),
        intake_key: intent.intake_key.clone(),
        source_key,
        source_revision,
        generation: intent.generation.clone(),
        pkgbase: recipe.pkgbase.clone(),
        version: recipe.version.clone(),
        outputs: recipe.outputs.clone(),
        selected_output,
        arch: if recipe.arch.iter().any(|arch| arch == "x86_64") {
            "x86_64"
        } else {
            "any"
        }
        .to_owned(),
        maintainer,
        status,
        files: recipe.files.clone(),
        sources: recipe.sources.clone(),
        depends: recipe.depends.clone(),
        makedepends: recipe.makedepends.clone(),
        checkdepends: recipe.checkdepends.clone(),
        official_dependencies: recipe.depends.clone(),
        aur_dependencies: Vec::new(),
        snapshot_sha256: recipe.snapshot_sha256.clone(),
        graph_digest: recipe.graph_digest.clone(),
        builder_image: aur::BUILDER_IMAGE.to_owned(),
        builder_digest: aur::BUILDER_IMAGE_DIGEST.to_owned(),
        memory_limit_mb: aur::BUILDER_MEMORY_MB,
        cpus: aur::BUILDER_CPUS,
        pids_limit: aur::BUILDER_PIDS,
        build_timeout_seconds: aur::BUILDER_TIMEOUT_SECONDS,
        effects: vec![
            format!("Build {display} only inside the disposable unprivileged Arch builder"),
            "Reject any output whose name, version, architecture or dependency set changed".to_owned(),
            "Install the checked output through the shared Arch installer and keep recipe provenance".to_owned(),
        ],
        warnings: vec![
            "AUR is a recipe source, not a binary repository. Review every file and source pin.".to_owned(),
            "The builder has no network, display, host home or container-engine socket.".to_owned(),
        ],
    })
}

pub async fn apply_recipe_install(paths: &DesktopPaths, plan: &RecipePlan) -> Result<(), Failure> {
    use crate::services::packages::aur;
    let selected = plan
        .selected_output
        .as_deref()
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let intent = Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        recipe_key: plan.recipe_key.clone(),
        intake_key: plan.intake_key.clone(),
        generation: plan.generation.clone(),
        choice: Some(selected.to_owned()),
        ..Intent::default()
    };
    let (recipe, _, _, _, _) = load_recipe_snapshot(paths, &intent)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if recipe.graph_digest != plan.graph_digest {
        return Err(Failure::Known("recipe_changed".to_owned()));
    }
    recipe_slot_conflict(&recipe.outputs)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let profiles = crate::services::packages::guest::arch_profile();
    let scratch = paths.staging_root(&plan.operation_key).join("builder");
    if scratch.exists() {
        let _ = fs::remove_dir_all(&scratch);
    }
    fs::create_dir_all(&scratch).map_err(|error| Failure::Known(format!("storage:{error}")))?;
    for (path, bytes) in recipe.raw_files.iter() {
        let target = scratch.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| Failure::Known(format!("storage:{error}")))?;
        }
        if path.contains("..") || target.strip_prefix(&scratch).is_err() {
            let _ = fs::remove_dir_all(&scratch);
            return Err(Failure::Known("invalid_snapshot".to_owned()));
        }
        fs::write(&target, bytes).map_err(|error| Failure::Known(format!("storage:{error}")))?;
    }
    let built = aur::build_recipe(
        profiles,
        &plan.operation_key,
        &plan.installation_key,
        &scratch,
        &recipe,
        selected,
    )
    .await;
    let built = match built {
        Ok(built) => built,
        Err(error) => {
            let _ = fs::remove_dir_all(&scratch);
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let output_intake = generate_key();
    let output_dir = paths.staging_root(&output_intake);
    fs::create_dir_all(&output_dir).map_err(|error| {
        let _ = fs::remove_dir_all(&scratch);
        Failure::Known(format!("storage:{error}"))
    })?;
    let output_path = output_dir.join("input");
    fs::copy(&built.output_path, &output_path).map_err(|error| {
        let _ = fs::remove_dir_all(&scratch);
        Failure::Known(format!("storage:{error}"))
    })?;
    let output_sha256 = built.output_sha256.clone();
    let pacman_intent = Intent {
        marker: "aur".to_owned(),
        provider: Some("pacman".to_owned()),
        intake_key: Some(output_intake),
        source_name: Some(format!("{selected}-{}.pkg.tar.zst", plan.version)),
        source_sha256: Some(output_sha256.clone()),
        installation_key: Some(plan.installation_key.clone()),
        ..Intent::default()
    };
    let mut pacman_plan = plan_pacman_install(paths, &plan.operation_key, &pacman_intent)
        .await
        .map_err(|error| {
            let _ = fs::remove_dir_all(&scratch);
            Failure::Known(error.code.to_owned())
        })?;
    if pacman_plan.native_id != selected || pacman_plan.version != plan.version || pacman_plan.arch != plan.arch {
        let _ = fs::remove_dir_all(&scratch);
        return Err(Failure::Known("output_changed".to_owned()));
    }
    pacman_plan.trust = crate::services::packages::pacman::TRUST_AUR.to_owned();
    pacman_plan.source_label = format!("AUR {}", plan.pkgbase);
    pacman_plan.source_key = None;
    pacman_plan.source_revision = None;
    pacman_plan.offer_key = None;
    pacman_plan.offer_generation = None;
    pacman_plan.recipe = Some(RecipeProvenance {
        pkgbase: plan.pkgbase.clone(),
        version: plan.version.clone(),
        graph_digest: plan.graph_digest.clone(),
        snapshot_sha256: plan.snapshot_sha256.clone(),
        output_sha256,
        build_seconds_millis: (built.build_seconds * 1000.0).round() as u64,
        peak_memory_bytes: built.peak_memory_bytes,
        builder_image: aur::BUILDER_IMAGE.to_owned(),
        builder_digest: aur::BUILDER_IMAGE_DIGEST.to_owned(),
        source_key: plan.source_key.clone(),
    });
    let applied = apply_pacman_install(paths, &pacman_plan).await;
    let _ = fs::remove_dir_all(&scratch);
    applied
}

pub async fn observe_recipe_install(plan: &RecipePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest {
        image_id,
        recipe_digest,
        ..
    } = receipt.locator
    else {
        return Observation::Different;
    };
    if recipe_digest.as_deref() != Some(plan.graph_digest.as_str()) {
        return Observation::Different;
    }
    match crate::services::packages::pacman::observe_image(
        &image_id,
        plan.selected_output.as_deref().unwrap_or(&plan.pkgbase),
    )
    .await
    {
        Ok(observed) => {
            let version = match observed.epoch {
                Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                None => format!("{}-{}", observed.version, observed.release),
            };
            if version == plan.version && observed.arch == plan.arch {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}

pub async fn complete_recipe_install(plan: &RecipePlan) -> Result<(), Failure> {
    let installation = load_installation(&plan.installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    Err(Failure::Known("not_published".to_owned()))
}

#[derive(Debug, Clone)]
struct ApkSourceConfig {
    profile: String,
    base_url: String,
    branch: String,
    component: String,
    architectures: Vec<String>,
    key_id: String,
    public_key: String,
    repositories: String,
    fingerprint: String,
    endpoint_key: String,
    cache_key: String,
    config_json: String,
    verification_json: String,
    key_path: String,
    trust: String,
    metadata_trust: String,
    source_key: String,
    source_revision: i64,
}

async fn apk_source(intent: &Intent) -> Result<Option<ApkSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Alpine source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Alpine source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Alpine source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::apk_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(ApkSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        branch: normalized.branch,
        component: normalized.component,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        repositories: normalized.repositories,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

fn prepare_apk_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&ApkSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::apk;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.apk");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        let normalized = apk::NormalizedApkSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            branch: source.branch.clone(),
            component: source.component.clone(),
            repo_id: source.component.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repositories: source.repositories.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        apk::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        apk::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_apk_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<ApkInstallPlan, PlanFailure> {
    use crate::services::packages::{apk, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Alpine package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package =
        blocking_plan(move || apk::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message)))
            .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    let profile = guest::alpine_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Alpine target",
        ));
    }
    let runtime = guest::inspect_image(&profile.test_image_reference)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if runtime.id != profile.verified_test_image_digest {
        return Err(PlanFailure::new(
            "runtime_changed",
            "the pinned Alpine runtime image does not match the profile",
        ));
    }
    let source = apk_source(intent).await?;
    let (snapshot, offers) = if let Some(source) = source.as_ref() {
        let normalized = apk::NormalizedApkSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            branch: source.branch.clone(),
            component: source.component.clone(),
            repo_id: source.component.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repositories: source.repositories.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        let snapshot = apk::fetch_snapshot(&normalized)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.full_version() == package.full_version())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_snapshot",
                    "the reviewed Alpine package is no longer in the signed index",
                )
            })?;
        let arch_matches = offer.arch == package.arch || (package.arch == "noarch" && offer.arch == profile.guest_arch);
        if !arch_matches || !apk::checksum_matches(&offer.checksum, &std::fs::read(&staged).unwrap_or_default()) {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the reviewed Alpine package no longer matches the signed index",
            ));
        }
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        apk::verify_package_with_key(&source.public_key, &bytes, &source.key_id)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        (Some(snapshot), true)
    } else {
        (None, false)
    };
    let (_, mounts) = prepare_apk_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = (!offers).then_some("/home/ubuntu/aio/payload.apk");
    let normalized = source.as_ref().map(|source| apk::NormalizedApkSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        branch: source.branch.clone(),
        component: source.component.clone(),
        repo_id: source.component.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repositories: source.repositories.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    let snapshot_digest = snapshot.as_ref().map(|snapshot| snapshot.digest.clone());
    let plan = apk::resolve_transaction(&apk::ApkResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        offers: snapshot
            .as_ref()
            .map(|snapshot| snapshot.offers.as_slice())
            .unwrap_or_default(),
        expected_snapshot: snapshot_digest.as_deref(),
        package: &package.name,
        version: &package.full_version(),
        local_path,
        local_conflicts: &package.conflicts,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the Alpine resolver requested a non-install action",
        ));
    }
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
        .unwrap_or_else(|| "Local Alpine package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| apk::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| apk::METADATA_SIGNED.to_owned());
    let target_id = apk::target_id();
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(ApkInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: apk::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        package_name: package.package_name(),
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.compressed_size,
        trust,
        metadata_trust,
        source_key: source.as_ref().map(|source| source.source_key.clone()),
        source_revision: source.as_ref().map(|source| source.source_revision),
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.depends.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size,
        entry_id,
        executable,
        runtime_reference: profile.test_image_reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        snapshot: if snapshot_digest.is_empty() {
            "local".to_owned()
        } else {
            snapshot_digest[..16].to_owned()
        },
        snapshot_digest,
        effects: vec![
            "Verify the signed Alpine index and exact package checksum".to_owned(),
            "Resolve and apply the exact apk transaction inside the musl guest".to_owned(),
            "Read the installed apk database and file ownership back before publishing".to_owned(),
        ],
        warnings: vec![
            "Alpine packages are musl binaries and never run on the glibc host.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

#[derive(Debug, Clone)]
struct XbpsSourceConfig {
    profile: String,
    base_url: String,
    release: String,
    architectures: Vec<String>,
    key_id: String,
    public_key: String,
    fingerprint: String,
    endpoint_key: String,
    cache_key: String,
    config_json: String,
    verification_json: String,
    repodata: String,
    key_path: String,
    trust: String,
    metadata_trust: String,
    source_key: String,
    source_revision: i64,
}

async fn xbps_source(intent: &Intent) -> Result<Option<XbpsSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Void source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Void source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Void source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::xbps_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(XbpsSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        release: normalized.release,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        repodata: normalized.repodata,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

async fn xbps_offer_snapshot(intent: &Intent) -> Result<Option<String>, PlanFailure> {
    let Some(offer_key) = intent.offer_key.as_deref() else {
        return Ok(None);
    };
    let metadata: Option<String> =
        laravel::db::query!("SELECT metadata_json FROM offers WHERE offer_key = {offer_key} LIMIT 1")
            .select()
            .await
            .map_err(database_failure)?
            .first()
            .and_then(|row| row.try_get("metadata_json").ok());
    let metadata: serde_json::Value = metadata
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(|| PlanFailure::new("invalid_offer", "the Void offer metadata is missing"))?;
    Ok(metadata
        .get("snapshot_digest")
        .and_then(|value| value.as_str())
        .map(str::to_owned))
}

fn prepare_xbps_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    package: &crate::services::packages::xbps::XbpsPackage,
    source: Option<&XbpsSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::xbps;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let filename = format!("{}-{}.{}.xbps", package.name, package.version, package.arch);
    let target = root.join(&filename);
    link_or_copy(&staged, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let signature = paths.staging_root(intake_key).join("input.sig2");
    if signature.exists() {
        let target = root.join(format!("{filename}.sig2"));
        link_or_copy(&signature, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    }
    if let Some(source) = source {
        let normalized = xbps::NormalizedXbpsSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            release: source.release.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repodata: source.repodata.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        xbps::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        xbps::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_xbps_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<XbpsInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, xbps};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Void package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package = blocking_plan(move || {
        xbps::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    let profile = guest::void_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Void glibc target",
        ));
    }
    let runtime = guest::inspect_image(&profile.test_image_reference)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if runtime.id != profile.verified_test_image_digest {
        return Err(PlanFailure::new(
            "runtime_changed",
            "the pinned Void runtime image does not match the profile",
        ));
    }
    let source = xbps_source(intent).await?;
    let snapshot_digest = if let Some(source) = source.as_ref() {
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        let signature = fs::read(paths.staging_root(&intake_key).join("input.sig2"))
            .map_err(|_| PlanFailure::new("signature_missing", "the Void package signature is missing"))?;
        xbps::verify_package_signature(&source.public_key, &bytes, &signature)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        xbps_offer_snapshot(intent).await?
    } else {
        None
    };
    let (_, mounts) = prepare_xbps_mounts(paths, &intake_key, &package, source.as_ref())?;
    let local_path = source.is_none().then(|| {
        format!(
            "/home/ubuntu/aio/{}-{}.{}.xbps",
            package.name, package.version, package.arch
        )
    });
    let normalized = source.as_ref().map(|source| xbps::NormalizedXbpsSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repodata: source.repodata.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    let plan = Box::pin(xbps::resolve_transaction(&xbps::XbpsResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        expected_snapshot: snapshot_digest.as_deref(),
        package: &package.name,
        version: &package.full_version(),
        local_path: local_path.as_deref(),
        local_conflicts: &package.conflicts,
    }))
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the XBPS resolver requested a non-install action",
        ));
    }
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
        .unwrap_or_else(|| "Local Void package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| xbps::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| xbps::METADATA_PINNED.to_owned());
    let target_id = xbps::target_id();
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(XbpsInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: xbps::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        package_name: package.package_name(),
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.compressed_size,
        trust,
        metadata_trust,
        source_key: source.as_ref().map(|source| source.source_key.clone()),
        source_revision: source.as_ref().map(|source| source.source_revision),
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.depends.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size,
        entry_id,
        executable,
        runtime_reference: profile.test_image_reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        snapshot: if snapshot_digest.is_empty() {
            "local".to_owned()
        } else {
            snapshot_digest[..16].to_owned()
        },
        snapshot_digest,
        effects: vec![
            "Verify the pinned Void repodata SHA-256 and package signature".to_owned(),
            "Resolve and apply the exact XBPS transaction inside the glibc guest".to_owned(),
            "Read the installed XBPS database and file ownership back before publishing".to_owned(),
        ],
        warnings: vec![
            "Void packages run only inside the pinned glibc guest, never on the host.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

#[derive(Debug, Clone)]
struct SlackSourceConfig {
    profile: String,
    base_url: String,
    release: String,
    architectures: Vec<String>,
    key_id: String,
    public_key: String,
    fingerprint: String,
    endpoint_key: String,
    cache_key: String,
    config_json: String,
    verification_json: String,
    checksums: String,
    packages: String,
    key_path: String,
    trust: String,
    metadata_trust: String,
    source_key: String,
    source_revision: i64,
}

async fn slackware_source(intent: &Intent) -> Result<Option<SlackSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Slackware source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Slackware source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Slackware source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::slackware_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(SlackSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        release: normalized.release,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        checksums: normalized.checksums,
        packages: normalized.packages,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

fn prepare_slackware_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    basename: &str,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::slackware;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let target = root.join(basename);
    link_or_copy(&staged, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    slackware::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_slackware_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<SlackInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, slackware};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Slackware package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let package_name = intent
        .source_name
        .clone()
        .filter(|name| name.ends_with(".tgz") || name.ends_with(".txz"))
        .ok_or_else(|| PlanFailure::new("invalid_name", "the Slackware package basename is missing"))?;
    let inspect_path = staged.clone();
    let inspect_name = package_name.clone();
    let package = blocking_plan(move || {
        slackware::inspect_named(&inspect_path, &inspect_name)
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    let profile = guest::slackware_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Slackware64 target",
        ));
    }
    let runtime = guest::inspect_image(&profile.test_image_reference)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if runtime.id != profile.verified_test_image_digest {
        return Err(PlanFailure::new(
            "runtime_changed",
            "the pinned Slackware runtime image does not match the profile",
        ));
    }
    slackware::check_base_requirements(&runtime.id, &package)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    slackware::check_base_files(&runtime.id, &package)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = slackware_source(intent).await?;
    let mut snapshot_digest = None;
    if let Some(source) = source.as_ref() {
        let normalized = slackware::NormalizedSlackwareSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            release: source.release.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            checksums: source.checksums.clone(),
            packages: source.packages.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        let snapshot = Box::pin(slackware::fetch_snapshot(&normalized))
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.tuple() == package.tuple())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_release",
                    "the reviewed Slackware package is no longer in the release tree",
                )
            })?;
        if offer.arch != package.arch {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the Slackware offer architecture changed",
            ));
        }
        let signature = fs::read(paths.staging_root(&intake_key).join("input.asc"))
            .map_err(|_| PlanFailure::new("signature_missing", "the Slackware package signature is missing"))?;
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        slackware::verify_package_signature(&source.public_key, &signature, &bytes)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        snapshot_digest = Some(snapshot.digest);
    }
    let basename = package_name;
    let (_, _mounts) = prepare_slackware_mounts(paths, &intake_key, &basename)?;
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let target_id = slackware::target_id();
    let source_label = source
        .as_ref()
        .map(|source| source.base_url.clone())
        .unwrap_or_else(|| "Local Slackware package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| slackware::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| slackware::METADATA_SIGNED_CHECKSUMS.to_owned());
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(SlackInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: slackware::target_revision(),
        native_id: package.name.clone(),
        version: package.version.clone(),
        arch: package.arch.clone(),
        build: package.build.clone(),
        package_name: package.package_name.clone(),
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.compressed_size,
        trust,
        metadata_trust,
        source_key: source.as_ref().map(|source| source.source_key.clone()),
        source_revision: source.as_ref().map(|source| source.source_revision),
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.requires.clone(),
        scripts: package.scripts.clone(),
        interpreter: package.interpreter.clone(),
        files: package.files.clone(),
        resolved: vec![slackware::SlackTarget {
            name: package.name.clone(),
            version: package.version.clone(),
            arch: package.arch.clone(),
            build: package.build.clone(),
            filename: basename.clone(),
        }],
        installed_bytes: package.installed_size,
        entry_id,
        executable,
        runtime_reference: profile.test_image_reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        snapshot: if snapshot_digest.is_empty() {
            "local".to_owned()
        } else {
            snapshot_digest[..16].to_owned()
        },
        snapshot_digest,
        effects: vec![
            "Check the pinned Slackware release tree, package identity and base prerequisites".to_owned(),
            "Keep install/doinst.sh inert until confirmation; installpkg runs only in the private guest".to_owned(),
            "Read the Slackware package log and owned entry back before publishing".to_owned(),
        ],
        warnings: vec![
            "Slackware pkgtools has no dependency solver; the single reviewed package is installed on the pinned base"
                .to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

pub async fn apply_slackware_install(paths: &DesktopPaths, plan: &SlackInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{guest, slackware};
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if !guest::runtime_image_matches(profile, &plan.runtime_digest).await {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let _source = slackware_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    if plan.source_key.is_some() {
        let expected = xbps_offer_snapshot(&Intent {
            offer_key: plan.offer_key.clone(),
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if expected.as_deref() != Some(plan.snapshot_digest.as_str()) {
            return Err(Failure::Known("stale_release".to_owned()));
        }
    }
    let basename = plan
        .resolved
        .first()
        .map(|target| target.filename.clone())
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let (_, mounts) = prepare_slackware_mounts(paths, &plan.intake_key, &basename)
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
        "scripts": plan.scripts,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            slackware::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            slackware::ownership_slot(&plan.native_id, &plan.arch),
            plan.version
        )),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let installed = slackware::install_package(&slackware::SlackApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        basename: &basename,
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match slackware::observe_image(
        &image.id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if observed.package != plan.package_name {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_slackware_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

async fn publish_slackware_install(
    paths: &DesktopPaths,
    plan: &SlackInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!(
                "slackware:{}-{}-{}-{}",
                plan.native_id, plan.version, plan.arch, plan.build
            ),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json}, \
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP, \
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

pub async fn complete_slackware_install(paths: &DesktopPaths, plan: &SlackInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::slackware::observe_image(
        &image.id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if observed.package != plan.package_name {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_slackware_install(paths, plan, profile, &image.id).await
}

pub async fn observe_slackware_install(plan: &SlackInstallPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::slackware::observe_image(
        &image_id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    {
        Ok(observed) if observed.package == plan.package_name => Observation::Exact,
        _ => Observation::Different,
    }
}

pub async fn apply_xbps_install(paths: &DesktopPaths, plan: &XbpsInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{guest, xbps};
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if plan.runtime_digest != profile.verified_test_image_digest {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let source = xbps_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    let normalized = source.as_ref().map(|source| xbps::NormalizedXbpsSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repodata: source.repodata.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    if plan.source_key.is_some() {
        let expected = xbps_offer_snapshot(&Intent {
            offer_key: plan.offer_key.clone(),
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if expected.as_deref() != Some(plan.snapshot_digest.as_str()) {
            return Err(Failure::Known("stale_repodata".to_owned()));
        }
    }
    let inspect_path = paths.staging_root(&plan.intake_key).join("input");
    let package = blocking_plan(move || {
        xbps::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let (_, mounts) = prepare_xbps_mounts(paths, &plan.intake_key, &package, source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            xbps::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            xbps::ownership_slot(&plan.native_id, &plan.arch),
            plan.version
        )),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let installed = xbps::install_transaction(&xbps::XbpsApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan
            .source_key
            .is_none()
            .then(|| {
                format!(
                    "/home/ubuntu/aio/{}-{}.{}.xbps",
                    plan.native_id, plan.version, plan.arch
                )
            })
            .as_deref(),
        targets: &plan.resolved,
        expected_snapshot: (!plan.snapshot_digest.is_empty()).then_some(plan.snapshot_digest.as_str()),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match xbps::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_xbps_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

async fn publish_xbps_install(
    paths: &DesktopPaths,
    plan: &XbpsInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("xbps:{}-{}-{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json}, \
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP, \
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

pub async fn complete_xbps_install(paths: &DesktopPaths, plan: &XbpsInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::xbps::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_xbps_install(paths, plan, profile, &image.id).await
}

pub async fn observe_xbps_install(plan: &XbpsInstallPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::xbps::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let profile = crate::services::packages::guest::profile_by_id(&plan.profile);
            let arch_matches = observed.arch == plan.arch
                || (plan.arch == "noarch" && profile.is_some_and(|profile| observed.arch == profile.guest_arch));
            if observed.version == plan.version && arch_matches {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}

pub async fn apply_apk_install(paths: &DesktopPaths, plan: &ApkInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{apk, guest};
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if plan.runtime_digest != profile.verified_test_image_digest {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let source = apk_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    let normalized = source.as_ref().map(|source| apk::NormalizedApkSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        branch: source.branch.clone(),
        component: source.component.clone(),
        repo_id: source.component.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repositories: source.repositories.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    if let Some(normalized) = normalized.as_ref() {
        let snapshot = apk::fetch_snapshot(normalized)
            .await
            .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if snapshot.digest != plan.snapshot_digest {
            return Err(Failure::Known("stale_snapshot".to_owned()));
        }
    }
    let (_, mounts) = prepare_apk_mounts(paths, &plan.intake_key, source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            apk::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            apk::ownership_slot(&plan.native_id, &plan.arch),
            plan.version
        )),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let installed = apk::install_transaction(&apk::ApkApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan.source_key.is_none().then_some("/home/ubuntu/aio/payload.apk"),
        targets: &plan.resolved,
        expected_snapshot: plan.source_key.is_some().then_some(plan.snapshot_digest.as_str()),
        expected_checksum: &plan.source_sha256,
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match apk::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_apk_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

async fn publish_apk_install(
    paths: &DesktopPaths,
    plan: &ApkInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("apk:{}-{}-{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json}, \
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP, \
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

pub async fn complete_apk_install(paths: &DesktopPaths, plan: &ApkInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::apk::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_apk_install(paths, plan, profile, &image.id).await
}

pub async fn observe_apk_install(plan: &ApkInstallPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::apk::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let profile = crate::services::packages::guest::profile_by_id(&plan.profile);
            let arch_matches = observed.arch == plan.arch
                || (plan.arch == "noarch" && profile.is_some_and(|profile| observed.arch == profile.guest_arch));
            if observed.version == plan.version && arch_matches {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}

pub async fn apply_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    if plan.mode == "native" {
        return apply_native_pacman_install(paths, plan).await;
    }
    use crate::services::packages::{guest, pacman};
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if plan.runtime_digest != profile.verified_test_image_digest {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let source = pacman_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    let official = plan.source_key.is_none() && plan.recipe.is_none() && plan.trust == pacman::TRUST_OFFICIAL;
    let normalized = if official {
        crate::services::packages::official::pacman_source()
    } else {
        source.as_ref().map(|source| pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: false,
        })
    };
    if let Some(normalized) = normalized.as_ref()
        && !official
    {
        let snapshot = pacman::fetch_snapshot(normalized)
            .await
            .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if snapshot.digest != plan.snapshot_digest {
            return Err(Failure::Known("stale_snapshot".to_owned()));
        }
    }
    let mount_source = if official {
        normalized
            .clone()
            .map(|normalized| pacman_config_from_normalized(normalized, String::new(), 0))
    } else {
        source
    };
    let (_, mounts) = prepare_pacman_mounts(paths, &plan.intake_key, mount_source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.recipe.is_some() { "recipe" } else if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
        "recipe": plan.recipe,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            pacman::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            pacman::ownership_slot(&plan.native_id, &plan.arch),
            plan.version
        )),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let installed = pacman::install_transaction(&pacman::PacmanApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan
            .source_key
            .is_none()
            .then_some("/home/ubuntu/aio/payload.pkg.tar.zst"),
        targets: &plan.resolved,
        expected_snapshot: plan.source_key.is_some().then_some(plan.snapshot_digest.as_str()),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match pacman::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed_version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if observed_version != plan.version || observed.arch != plan.arch {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_pacman_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

async fn apply_native_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Pacman) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.pkg.tar.zst")?;
    apply_native_install(
        paths,
        &plan.installation_key,
        &plan.operation_key,
        &plan.profile,
        &manager,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.channel,
        &plan.display_name,
        &plan.source_label,
        &plan.source_sha256,
        &plan.entry_id,
        &plan.executable,
        &payload,
    )
    .await
}

async fn publish_pacman_install(
    paths: &DesktopPaths,
    plan: &PacmanInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.recipe.is_some() {
                "recipe"
            } else if plan.source_key.is_some() {
                "source"
            } else {
                "file"
            }
            .to_owned(),
            label: plan.source_label.clone(),
            source_key: plan
                .recipe
                .as_ref()
                .and_then(|recipe| recipe.source_key.clone())
                .or_else(|| plan.source_key.clone()),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("pacman:{}-{}-{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: plan.recipe.as_ref().map(|recipe| recipe.graph_digest.clone()),
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json}, \
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP, \
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct RpmSourceConfig {
    profile: String,
    base_url: String,
    release: String,
    repo_id: String,
    architectures: Vec<String>,
    key_id: String,
    public_key: String,
    repo_file: String,
    fingerprint: String,
    endpoint_key: String,
    cache_key: String,
    config_json: String,
    verification_json: String,
    key_path: String,
    source_key: String,
    source_revision: i64,
    official: bool,
}

async fn rpm_source(intent: &Intent) -> Result<Option<RpmSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Fedora source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Fedora source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Fedora source changed; refresh the catalog",
        ));
    }
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    let base_url = config
        .get("base_url")
        .and_then(|value| value.as_str())
        .ok_or_else(|| PlanFailure::new("invalid_source", "the Fedora source URL is missing"))?
        .to_owned();
    let options = config.get("options").cloned().unwrap_or_default();
    let architectures = options
        .get("architectures")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let public_key = verification
        .get("public_key")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let key_id = verification
        .get("key_id")
        .and_then(|value| value.as_str())
        .unwrap_or("fedora")
        .to_owned();
    let release = options
        .get("release")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let repo_id = options
        .get("repo_id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let normalized = crate::services::packages::dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: source.label.clone(),
        enabled: source.enabled,
        base_url,
        release,
        repo_id,
        architectures,
        key_id,
        public_key,
        fingerprint: verification
            .get("fingerprint")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: crate::services::library::sha256_hex(source.endpoint_key.as_bytes()),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: String::new(),
        key_path: String::new(),
        trust: source.trust.clone(),
    };
    let mut normalized = normalized;
    normalized.repo_file = format!(
        "[{}]\nname=AIO {}\nbaseurl={}\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=0\nskip_if_unavailable=0\ngpgkey=file:///home/ubuntu/aio/keyrings/{}.asc\nmetadata_expire=0\n",
        normalized.repo_id, normalized.label, normalized.base_url, normalized.key_id
    );
    normalized.key_path = format!("/home/ubuntu/aio/keyrings/{}.asc", normalized.key_id);
    Ok(Some(RpmSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        release: normalized.release,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        repo_file: normalized.repo_file,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        source_key: source.public_key,
        source_revision: source.revision,
        official: false,
    }))
}

async fn rpm_plan_source(intent: &Intent) -> Result<Option<RpmSourceConfig>, PlanFailure> {
    if let Some(source) = rpm_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::dnf_source()
    {
        return Ok(Some(RpmSourceConfig {
            profile: normalized.profile,
            base_url: normalized.base_url,
            release: normalized.release,
            repo_id: normalized.repo_id,
            architectures: normalized.architectures,
            key_id: normalized.key_id,
            public_key: normalized.public_key,
            repo_file: normalized.repo_file,
            fingerprint: normalized.fingerprint,
            endpoint_key: normalized.endpoint_key,
            cache_key: normalized.cache_key,
            config_json: normalized.config_json,
            verification_json: normalized.verification_json,
            key_path: normalized.key_path,
            source_key: String::new(),
            source_revision: 0,
            official: true,
        }));
    }
    Ok(None)
}

fn prepare_rpm_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&RpmSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::dnf;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.rpm");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        let normalized = dnf::NormalizedDnfSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            release: source.release.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repo_file: source.repo_file.clone(),
            key_path: source.key_path.clone(),
            trust: crate::services::packages::dnf::TRUST_PACKAGE_SIGNED.to_owned(),
        };
        dnf::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        dnf::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_rpm_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<RpmInstallPlan, PlanFailure> {
    use crate::services::packages::{dnf, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged RPM package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package =
        blocking_plan(move || dnf::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message)))
            .await?;
    if package.is_source() {
        return Err(PlanFailure::new(
            "source_rpm",
            "a source RPM cannot be installed as a binary package",
        ));
    }
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(manager) = crate::services::packages::host::detect()
        && matches!(manager, crate::services::packages::host::HostManager::Dnf5 { .. })
        && manager.accepts_arch(&package.arch)
    {
        let (entry_id, executable, display_name) = package
            .desktop_entry
            .clone()
            .zip(package.entry_command.clone())
            .map(|(entry, command)| {
                let executable = if command[0].starts_with('/') {
                    command[0].clone()
                } else {
                    package
                        .files
                        .iter()
                        .find(|path| path.ends_with(&format!("/{}", command[0])))
                        .cloned()
                        .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
                };
                let mut command = command;
                command[0] = executable.clone();
                (
                    entry,
                    command,
                    package.display_name.clone().unwrap_or_else(|| package.name.clone()),
                )
            })
            .or_else(|| {
                package
                    .files
                    .iter()
                    .find(|path| *path == &format!("/usr/bin/{}", package.name))
                    .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
            })
            .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
        let payload_path = paths.staging_root(&intake_key).join("payload.rpm");
        link_or_copy(&staged, &payload_path).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let scratch = paths.staging_root(&intake_key).join("native");
        fs::create_dir_all(&scratch).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let native = crate::services::packages::host::resolve(
            &manager,
            &payload_path,
            &package.name,
            &package.full_version(),
            &package.arch,
            &scratch,
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host DNF5 package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local RPM package".to_owned());
        return Ok(RpmInstallPlan {
            installation_key,
            operation_key: operation_key.to_owned(),
            intake_key,
            mode: "native".to_owned(),
            provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
            profile: manager.profile(),
            target_id: target_id.clone(),
            target_revision: "host".to_owned(),
            native_id: package.name.clone(),
            version: package.full_version(),
            arch: package.arch.clone(),
            nevra: package.nevra(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.size,
            trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            offer_generation: None,
            declared_dependencies: package.requires.clone(),
            resolved: native.resolved,
            installed_bytes: native.installed_bytes,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host DNF5 package · {}", package.name),
            effects: vec![
                format!(
                    "Install {} {} with the host DNF5 package manager",
                    package.name,
                    package.full_version()
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed NEVRA with rpm before publishing".to_owned(),
            ],
            warnings,
        });
    }
    let profile = guest::fedora_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Fedora target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = rpm_plan_source(intent).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let (_, mounts) = prepare_rpm_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = if source.is_none() || official {
        Some("/home/ubuntu/aio/payload.rpm")
    } else {
        None
    };
    let nevra = package.nevra();
    let normalized = source.as_ref().map(|source| dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: source.repo_file.clone(),
        key_path: source.key_path.clone(),
        trust: dnf::TRUST_PACKAGE_SIGNED.to_owned(),
    });
    let plan = dnf::resolve_transaction(&dnf::RpmResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path,
        nevra: &nevra,
        verify_local: !official,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the Fedora resolver requested a non-install action",
        ));
    }
    if !plan.install.iter().any(|item| item == &nevra)
        && !plan
            .install
            .iter()
            .any(|item| item.starts_with(&format!("{}-", package.name)))
    {
        return Err(PlanFailure::new(
            "resolve_mismatch",
            "the resolver did not select the reviewed package",
        ));
    }
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let source_label = if official {
        "Official Fedora repositories".to_owned()
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local RPM package".to_owned())
    };
    let trust = if official {
        "official_repository"
    } else if source.is_some() {
        dnf::TRUST_PACKAGE_SIGNED
    } else {
        dnf::TRUST_LOCAL
    };
    let target_id = dnf::target_id();
    Ok(RpmInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: dnf::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        nevra,
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.size,
        trust: trust.to_owned(),
        source_key: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_key.clone())
        },
        source_revision: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_revision)
        },
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.requires.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size.unwrap_or(0) * 1024,
        entry_id,
        executable,
        runtime_reference: runtime.reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        effects: vec![
            "Resolve the exact RPM and its dependencies with the stored DNF5 transaction".to_owned(),
            "Verify package signatures and apply the approved transaction".to_owned(),
            "Read the installed NEVRA and file ownership back with rpm before publishing".to_owned(),
        ],
        warnings: vec!["The shared base layers and user data are kept on removal.".to_owned()],
    })
}

pub async fn apply_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{dnf, guest};
    if plan.mode == "native" {
        return apply_native_rpm_install(paths, plan).await;
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if !guest::runtime_image_matches(profile, &plan.runtime_digest).await {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let source = rpm_plan_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        offer_key: plan.offer_key.clone(),
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let official = source.as_ref().is_some_and(|source| source.official);
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    let (_, mounts) = prepare_rpm_mounts(paths, &plan.intake_key, source.as_ref()).map_err(|error| {
        eprintln!("mount error {} {}", error.code, error.message);
        Failure::Known(error.code.to_owned())
    })?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0rpm\0{}\0{}\0{}",
            plan.native_id, plan.arch, plan.version
        )),
        app_key: sha256_hex(format!("app\0rpm\0{}\0{}\0{}", plan.native_id, plan.arch, plan.version)),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let normalized = source.as_ref().map(|source| dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: source.repo_file.clone(),
        key_path: source.key_path.clone(),
        trust: dnf::TRUST_PACKAGE_SIGNED.to_owned(),
    });
    let nevras: Vec<String> = plan
        .resolved
        .iter()
        .filter(|nevra| *nevra != &plan.nevra)
        .cloned()
        .collect();
    let log_path = crate::services::operation_log::log_path(&paths.data_dir, &plan.operation_key);
    let installed = dnf::install_transaction(&dnf::RpmApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: Some("/home/ubuntu/aio/payload.rpm"),
        nevras: &nevras,
        verify_local: !official,
        log_path: log_path.as_deref(),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: reading back the installed RPM identity…",
    );
    let observed = match dnf::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed_version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if observed_version != plan.version || observed.arch != plan.arch {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: publishing the desktop entry and installation receipt…",
    );
    publish_rpm_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

async fn apply_native_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Dnf5 { .. }) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.rpm")?;
    apply_native_install(
        paths,
        &plan.installation_key,
        &plan.operation_key,
        &plan.profile,
        &manager,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.channel,
        &plan.display_name,
        &plan.source_label,
        &plan.source_sha256,
        &plan.entry_id,
        &plan.executable,
        &payload,
    )
    .await
}

async fn publish_rpm_install(
    paths: &DesktopPaths,
    plan: &RpmInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("rpm:{}", plan.nevra),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

pub async fn apply_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{apt, guest};
    if plan.mode == "native" {
        return apply_native_deb_install(paths, plan).await;
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if !guest::runtime_image_matches(profile, &plan.runtime_digest).await {
        return Err(Failure::Known("runtime_changed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let source = if plan.trust == "official_repository" {
        deb_plan_source(
            &Intent {
                source_key: None,
                offer_key: None,
                ..Intent::default()
            },
            profile,
        )
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
    } else {
        deb_source(&Intent {
            source_key: plan.source_key.clone(),
            source_revision: plan.source_revision,
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
    };
    let (_, mounts) = prepare_deb_mounts(paths, &plan.intake_key, source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0deb\0{}\0{}\0{}",
            plan.native_id, plan.arch, plan.version
        )),
        app_key: sha256_hex(format!("app\0deb\0{}\0{}\0{}", plan.native_id, plan.arch, plan.version)),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let installed = apt::install_staged(&apt::AptStagedRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        package: &plan.native_id,
        version: &plan.version,
        architecture: &plan.arch,
        artifact_path: "/home/ubuntu/aio/payload.deb",
        approved: &plan.resolved,
        update_sources: source.is_some(),
        host_network: source.is_some(),
    })
    .await;
    let (_, image) = match installed {
        Ok(installed) => installed,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match apt::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if observed.version != plan.version || observed.architecture != plan.arch {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_deb_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

fn link_or_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        return Ok(());
    }
    match fs::hard_link(source, target) {
        Ok(()) => Ok(()),
        Err(_) => fs::copy(source, target).map(|_| ()),
    }
}

fn prepare_native_payload(
    paths: &DesktopPaths,
    intake_key: &str,
    filename: &str,
) -> Result<std::path::PathBuf, Failure> {
    use std::os::unix::fs::PermissionsExt;
    let root = paths.staging_root(intake_key);
    let staged = root.join("input");
    verify_staged_file(&staged).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let payload = root.join(filename);
    link_or_copy(&staged, &payload).map_err(|error| Failure::Known(format!("storage:{error}")))?;
    fs::set_permissions(&payload, fs::Permissions::from_mode(0o600))
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    Ok(payload)
}

fn authorization_marker(paths: &DesktopPaths, operation_key: &str) -> PathBuf {
    crate::services::operation_log::marker_path(&paths.data_dir, operation_key)
        .unwrap_or_else(|| paths.data_dir.join(format!("operation-logs/{operation_key}.auth")))
}

fn watch_authorization(operation_key: String, marker: PathBuf, phase: &'static str) -> tokio::task::JoinHandle<()> {
    laravel::task::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if marker.exists() {
                let _ = db::query!(
                    "UPDATE operations SET phase = {phase}, updated_at = CURRENT_TIMESTAMP \
                     WHERE public_key = {operation_key} AND state = 'applying'"
                )
                .update()
                .await;
                break;
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn apply_native_install(
    paths: &DesktopPaths,
    installation_key: &str,
    operation_key: &str,
    profile: &str,
    manager: &crate::services::packages::host::HostManager,
    native_id: &str,
    version: &str,
    arch: &str,
    channel: &str,
    display_name: &str,
    source_label: &str,
    source_sha256: &str,
    entry_id: &str,
    executable: &[String],
    payload: &std::path::Path,
) -> Result<(), Failure> {
    use crate::services::packages::host;
    if Installation::query()
        .filter(Installation::public_key.eq(installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let origin_json = serde_json::json!({
        "kind": "file",
        "label": source_label,
        "target": channel,
        "trust": "host_repository",
    })
    .to_string();
    create!(Installation {
        public_key: installation_key.to_owned(),
        ownership_key: sha256_hex(format!("ownership\0native\0{native_id}\0{arch}\0{version}")),
        app_key: sha256_hex(format!("app\0native\0{native_id}\0{arch}\0{version}")),
        provider: host::PROVIDER_NATIVE.to_owned(),
        profile: profile.to_owned(),
        native_id: native_id.to_owned(),
        version: version.to_owned(),
        arch: arch.to_owned(),
        channel: channel.to_owned(),
        display_name: display_name.to_owned(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: None,
        source_revision: None,
        origin_json,
        artifact_pin: source_sha256.to_owned(),
        created_by_operation_key: operation_key.to_owned(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;
    let hash_path = payload.to_path_buf();
    let actual_pin = tokio::task::spawn_blocking(move || crate::services::library::sha256_file(&hash_path))
        .await
        .map_err(|error| Failure::Known(format!("storage_failed:{error}")))?
        .map_err(|error| Failure::Known(format!("unreadable:{error}")))?;
    if actual_pin != source_sha256 {
        close_reservation(installation_key).await;
        return Err(Failure::Known("input_changed".to_owned()));
    }
    let log_path = crate::services::operation_log::prepare(&paths.data_dir, operation_key).ok();
    crate::services::operation_log::append_line(
        &paths.data_dir,
        operation_key,
        &format!(
            "AIO PAC Manager: installing {native_id} {version} with host {}",
            manager.id()
        ),
    );
    let auth_marker = authorization_marker(paths, operation_key);
    if let Some(parent) = auth_marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&auth_marker);
    let watcher = watch_authorization(operation_key.to_owned(), auth_marker.clone(), "install");
    let installed = host::install(
        manager,
        payload,
        native_id,
        version,
        Some(&auth_marker),
        log_path.as_deref(),
    )
    .await;
    watcher.abort();
    let _ = fs::remove_file(&auth_marker);
    if let Err(error) = installed {
        crate::services::operation_log::append_line(
            &paths.data_dir,
            operation_key,
            &format!("AIO PAC Manager: host package manager failed ({})", error.code),
        );
        close_reservation(installation_key).await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    let observed = match host::query(manager, native_id).await {
        Ok(Some(observed)) => observed,
        Ok(None) => {
            return Err(Failure::Known("identity_changed".to_owned()));
        }
        Err(error) => {
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if observed.version != version || observed.arch != arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    let discovered = match host::discover_entry(manager, native_id).await {
        Ok(entry) => Some(entry),
        Err(_) if entry_id.is_empty() || executable.is_empty() => {
            return Err(Failure::Known("no_entrypoint".to_owned()));
        }
        Err(_) => None,
    };
    if let Some(display_name) = discovered.as_ref().and_then(|entry| entry.display_name.clone()) {
        let installation_key = installation_key.to_owned();
        let _ = db::query!(
            "UPDATE installations SET display_name = {display_name}, updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key}"
        )
        .update()
        .await;
    }
    let (entry_id, executable) = match discovered {
        Some(entry) => (entry.entry_id, entry.executable),
        None => (entry_id.to_owned(), executable.to_vec()),
    };
    publish_native_install(
        paths,
        installation_key,
        operation_key,
        profile,
        manager.id(),
        native_id,
        version,
        arch,
        channel,
        source_label,
        source_sha256,
        &entry_id,
        &executable,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn publish_native_install(
    paths: &DesktopPaths,
    installation_key: &str,
    operation_key: &str,
    profile: &str,
    manager_id: &str,
    native_id: &str,
    version: &str,
    arch: &str,
    channel: &str,
    source_label: &str,
    source_sha256: &str,
    entry_id: &str,
    executable: &[String],
) -> Result<(), Failure> {
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: installation_key.to_owned(),
        operation_key: operation_key.to_owned(),
        generation: 1,
        provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
        profile: profile.to_owned(),
        identity: ReceiptIdentity {
            native_id: native_id.to_owned(),
            version: version.to_owned(),
            arch: arch.to_owned(),
            channel: channel.to_owned(),
        },
        origin: ReceiptOrigin {
            kind: "file".to_owned(),
            label: source_label.to_owned(),
            source_key: None,
        },
        artifact_pin: source_sha256.to_owned(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Native {
            manager: manager_id.to_owned(),
            package: native_id.to_owned(),
            version: version.to_owned(),
            arch: arch.to_owned(),
            entry_id: sha256_hex(entry_id.as_bytes())[..32].to_owned(),
            executable: executable.to_vec(),
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = installation_key.to_owned();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Unknown(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Unknown("publication_failed".to_owned()));
    }
    Ok(())
}

async fn apply_native_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Apt { .. }) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.deb")?;
    apply_native_install(
        paths,
        &plan.installation_key,
        &plan.operation_key,
        &plan.profile,
        &manager,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.channel,
        &plan.display_name,
        &plan.source_label,
        &plan.source_sha256,
        &plan.entry_id,
        &plan.executable,
        &payload,
    )
    .await
}

async fn publish_deb_install(
    paths: &DesktopPaths,
    plan: &DebInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("deb:{}={}:{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Unknown(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Unknown("publication_failed".to_owned()));
    }
    Ok(())
}

/// Finish a post-commit receipt after a restart. The derived image and labels
/// prove the exact effect even when the process died before writing the receipt.
pub async fn complete_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    if plan.mode == "native" {
        return complete_native_install(
            paths,
            &plan.installation_key,
            &plan.operation_key,
            &plan.profile,
            &plan.native_id,
            &plan.version,
            &plan.arch,
            &plan.channel,
            &plan.source_label,
            &plan.source_sha256,
            &plan.entry_id,
            &plan.executable,
        )
        .await;
    }
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::dnf::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if version != plan.version || observed.arch != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_rpm_install(paths, plan, profile, &image.id).await
}

pub async fn complete_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    if plan.mode == "native" {
        return complete_native_install(
            paths,
            &plan.installation_key,
            &plan.operation_key,
            &plan.profile,
            &plan.native_id,
            &plan.version,
            &plan.arch,
            &plan.channel,
            &plan.source_label,
            &plan.source_sha256,
            &plan.entry_id,
            &plan.executable,
        )
        .await;
    }
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::pacman::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if version != plan.version || observed.arch != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_pacman_install(paths, plan, profile, &image.id).await
}

#[allow(clippy::too_many_arguments)]
async fn complete_native_install(
    paths: &DesktopPaths,
    installation_key: &str,
    operation_key: &str,
    profile: &str,
    native_id: &str,
    version: &str,
    arch: &str,
    channel: &str,
    source_label: &str,
    source_sha256: &str,
    entry_id: &str,
    executable: &[String],
) -> Result<(), Failure> {
    use crate::services::packages::host;
    let Some(installation) = load_installation(installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    match host::query(&manager, native_id).await {
        Ok(Some(observed)) if observed.version == version && observed.arch == arch => {}
        _ => {
            close_reservation(installation_key).await;
            return Err(Failure::Known("not_installed".to_owned()));
        }
    }
    let discovered = match host::discover_entry(&manager, native_id).await {
        Ok(entry) => Some(entry),
        Err(_) if entry_id.is_empty() || executable.is_empty() => {
            return Err(Failure::Known("no_entrypoint".to_owned()));
        }
        Err(_) => None,
    };
    if let Some(display_name) = discovered.as_ref().and_then(|entry| entry.display_name.clone()) {
        let installation_key = installation_key.to_owned();
        let _ = db::query!(
            "UPDATE installations SET display_name = {display_name}, updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key}"
        )
        .update()
        .await;
    }
    let (entry_id, executable) = match discovered {
        Some(entry) => (entry.entry_id, entry.executable),
        None => (entry_id.to_owned(), executable.to_vec()),
    };
    publish_native_install(
        paths,
        installation_key,
        operation_key,
        profile,
        manager.id(),
        native_id,
        version,
        arch,
        channel,
        source_label,
        source_sha256,
        &entry_id,
        &executable,
    )
    .await
}

pub async fn complete_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    if plan.mode == "native" {
        return complete_native_install(
            paths,
            &plan.installation_key,
            &plan.operation_key,
            &plan.profile,
            &plan.native_id,
            &plan.version,
            &plan.arch,
            &plan.channel,
            &plan.source_label,
            &plan.source_sha256,
            &plan.entry_id,
            &plan.executable,
        )
        .await;
    }
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::apt::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if observed.version != plan.version || observed.architecture != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_deb_install(paths, plan, profile, &image.id).await
}

pub async fn observe_rpm_install(plan: &RpmInstallPlan) -> Observation {
    if plan.mode == "native" {
        return observe_native_install(&plan.installation_key, &plan.native_id, &plan.version, &plan.arch).await;
    }
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::dnf::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let version = match observed.epoch {
                Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                None => format!("{}-{}", observed.version, observed.release),
            };
            if version == plan.version && observed.arch == plan.arch {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}

pub async fn observe_pacman_install(plan: &PacmanInstallPlan) -> Observation {
    if plan.mode == "native" {
        return observe_native_install(&plan.installation_key, &plan.native_id, &plan.version, &plan.arch).await;
    }
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::pacman::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let version = match observed.epoch {
                Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                None => format!("{}-{}", observed.version, observed.release),
            };
            if version == plan.version && observed.arch == plan.arch {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}

async fn observe_deb_install(plan: &DebInstallPlan) -> Observation {
    if plan.mode == "native" {
        return observe_native_install(&plan.installation_key, &plan.native_id, &plan.version, &plan.arch).await;
    }
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = parse_stored_receipt(&installation) else {
        let Some(profile) = crate::services::packages::guest::profile_by_id(&plan.profile) else {
            return Observation::Different;
        };
        let Ok(tag) = crate::services::packages::guest::image_tag(&plan.installation_key, 1) else {
            return Observation::Different;
        };
        let labels = crate::services::packages::guest::labels_for(
            profile,
            &plan.operation_key,
            &plan.installation_key,
            "installed",
        );
        let Ok(image) = crate::services::packages::guest::verify_image_labels(&tag, &labels).await else {
            return Observation::Absent;
        };
        return match crate::services::packages::apt::observe_image(&image.id, &plan.native_id).await {
            Ok(observed)
                if observed.version == plan.version
                    && observed.architecture == plan.arch
                    && plan.executable.first().is_some_and(|path| {
                        observed
                            .files
                            .iter()
                            .map(String::as_str)
                            .any(|file| file == path.as_str())
                    }) =>
            {
                Observation::Exact
            }
            _ => Observation::Different,
        };
    };
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        executable,
        ..
    } = &receipt.locator
    else {
        return Observation::Different;
    };
    let Some(profile) = crate::services::packages::guest::profile_by_digest(profile_digest) else {
        return Observation::Different;
    };
    let labels = crate::services::packages::guest::labels_for(
        profile,
        &receipt.operation_key,
        &installation.public_key,
        "installed",
    );
    match crate::services::packages::guest::verify_image(image_id, image_id, &labels).await {
        Ok(_) => {}
        Err(_) => {
            return Observation::Absent;
        }
    }
    match crate::services::packages::apt::observe_image(image_id, &plan.native_id).await {
        Ok(observed) if observed.version == plan.version && observed.architecture == plan.arch => {
            let executable_present = executable.first().is_some_and(|path| {
                observed
                    .files
                    .iter()
                    .map(String::as_str)
                    .any(|file| file == path.as_str())
            });
            if executable_present {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Ok(_) => Observation::Different,
        Err(_) => Observation::Absent,
    }
}

/// Build the removal review for one installed copy.
pub async fn plan_remove(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    operation_key: &str,
    expected_revision: i64,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    require_key(installation_key)
        .map_err(|_| PlanFailure::new("invalid_request", "the installation key is invalid"))?;
    if !matches!(mode, "remove" | "missing_entry") {
        return Err(PlanFailure::new("invalid_mode", "this removal mode is not available"));
    }
    let installation = Installation::query()
        .filter(Installation::public_key.eq(installation_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_installation", "the installation does not exist"))?;
    if installation.state == "removed" {
        return Err(PlanFailure::new(
            "already_removed",
            "this installation was already removed",
        ));
    }
    if installation.revision != expected_revision {
        return Err(PlanFailure::new("changed", "the installation changed; reload it"));
    }
    if installation.provider == crate::services::packages::guest::PROVIDER {
        return plan_guest_removal(&installation, operation_key, mode).await;
    }
    if installation.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return plan_native_removal(&installation, operation_key, mode).await;
    }
    #[cfg(feature = "flatpak")]
    if installation.provider == FLATPAK_PROVIDER {
        let removal = RemovePlan {
            installation_key: installation_key.to_owned(),
            operation_key: operation_key.to_owned(),
            mode: mode.to_owned(),
            revision: installation.revision,
            display_name: installation.display_name.clone(),
            provider: installation.provider.clone(),
            profile: installation.profile.clone(),
            version: installation.version.clone(),
            location_label: format!("apps/{installation_key}/"),
            retained_data_label: "Flatpak application data and other refs are kept".to_owned(),
            exports: Vec::new(),
            effects: vec![
                "Remove exactly this user Flatpak app ref".to_owned(),
                "Keep the shared runtime, other branches and user data".to_owned(),
                "Leave system Flatpak installations untouched".to_owned(),
            ],
            warnings: vec![
                "Only the user installation is changed. No system scope, global cleanup or dependency sweep runs."
                    .to_owned(),
            ],
        };
        flatpak_plan_remove(&installation, &removal)?;
        return Ok(removal);
    }
    #[cfg(not(feature = "flatpak"))]
    if installation.provider == FLATPAK_PROVIDER {
        return Err(PlanFailure::new(
            "provider_unavailable",
            "this build does not include the Flatpak provider",
        ));
    }
    let receipt = parse_stored_receipt(&installation);
    let app_dir = paths.app_dir(installation_key);
    let payload = receipt
        .as_ref()
        .and_then(|receipt| match &receipt.locator {
            crate::services::library::Locator::Portable { entry, .. } => Some(app_dir.join(entry)),
            _ => None,
        })
        .unwrap_or_else(|| app_dir.join(ENTRY));

    let (effects, warnings, exports) = if mode == "missing_entry" {
        if installation.state != "needs_repair" || installation.problem_code.as_deref() != Some("missing_entry") {
            return Err(PlanFailure::new(
                "not_missing",
                "only a copy whose absence was verified can be cleaned up this way",
            ));
        }
        if payload.exists() {
            return Err(PlanFailure::new("not_missing", "the installed copy is present again"));
        }
        let mut warnings = vec![
            "The application files are already gone. This removes only the manager's record and launcher.".to_owned(),
        ];
        if paths.app_dir(installation_key).exists() {
            warnings.push("Other files in the managed directory are preserved.".to_owned());
        }
        (
            vec![
                "Remove the manager's installation record".to_owned(),
                "Remove any remaining owned launcher metadata".to_owned(),
                "Do not run or reinstall the package".to_owned(),
            ],
            warnings,
            receipt.as_ref().map(export_names).unwrap_or_default(),
        )
    } else {
        if installation.state != "installed" {
            return Err(PlanFailure::new(
                "not_installed",
                "only a fully installed copy can be removed",
            ));
        }
        tracing::info!(installation = installation_key, "verifying installed copy for removal");
        verify_installed_files(paths, applications, installation_key, &installation)
            .await
            .map_err(|code| PlanFailure::new(code, "the installed copy is not intact; check it before removing"))?;
        tracing::info!(installation = installation_key, "installed copy verified for removal");
        let receipt = receipt.ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
        (
            vec![
                "Remove the manager-owned AppImage copy".to_owned(),
                "Remove the desktop menu entry".to_owned(),
                "Keep your original file and application data".to_owned(),
            ],
            Vec::new(),
            export_names(&receipt),
        )
    };

    Ok(RemovePlan {
        installation_key: installation_key.to_owned(),
        operation_key: operation_key.to_owned(),
        mode: mode.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name,
        provider: installation.provider,
        profile: installation.profile,
        version: installation.version,
        location_label: format!("apps/{installation_key}/"),
        retained_data_label: "Application data is kept on removal".to_owned(),
        exports,
        effects,
        warnings,
    })
}

/// Observe one installed copy and build the read-only check review.
pub async fn plan_check(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    expected_revision: i64,
) -> Result<CheckPlan, PlanFailure> {
    require_key(installation_key)
        .map_err(|_| PlanFailure::new("invalid_request", "the installation key is invalid"))?;
    let installation = Installation::query()
        .filter(Installation::public_key.eq(installation_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_installation", "the installation does not exist"))?;
    if installation.state == "removed" {
        return Err(PlanFailure::new(
            "already_removed",
            "this installation was already removed",
        ));
    }
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    if installation.revision != expected_revision {
        return Err(PlanFailure::new("changed", "the installation changed; reload it"));
    }
    if installation.provider == crate::services::packages::guest::PROVIDER {
        return plan_guest_check(paths, applications, &installation).await;
    }
    if installation.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return plan_native_check(&installation).await;
    }
    #[cfg(feature = "flatpak")]
    if installation.provider == FLATPAK_PROVIDER {
        let (status, problem_code, effects, warnings) = plan_flatpak_check(&installation);
        return Ok(CheckPlan {
            installation_key: installation_key.to_owned(),
            revision: installation.revision,
            display_name: installation.display_name,
            provider: installation.provider,
            profile: installation.profile,
            status,
            problem_code,
            missing_exports: Vec::new(),
            effects,
            warnings,
        });
    }
    #[cfg(not(feature = "flatpak"))]
    if installation.provider == FLATPAK_PROVIDER {
        return Ok(CheckPlan {
            installation_key: installation_key.to_owned(),
            revision: installation.revision,
            display_name: installation.display_name,
            provider: installation.provider,
            profile: installation.profile,
            status: "unavailable".to_owned(),
            problem_code: Some("provider_unavailable".to_owned()),
            missing_exports: Vec::new(),
            effects: vec!["Record that the provider cannot be observed.".to_owned()],
            warnings: vec!["This build does not include the Flatpak provider.".to_owned()],
        });
    }

    let observation = inspect_copy(paths, applications, installation_key, &installation);
    let (status, problem_code, missing_exports, effects, warnings) = match observation {
        CopyState::Exact => (
            "exact",
            None,
            Vec::new(),
            vec!["Record a fresh observation; no files change.".to_owned()],
            Vec::new(),
        ),
        CopyState::MissingExport(exports) => (
            "missing_export",
            Some("missing_export"),
            exports,
            vec![
                "Recreate only the missing desktop entry".to_owned(),
                "Do not reinstall or run the package".to_owned(),
            ],
            vec!["The installed copy is intact; only its launcher projection is missing.".to_owned()],
        ),
        CopyState::Absent(code) => (
            "absent",
            Some(code),
            Vec::new(),
            vec![
                "Record that the installed copy is missing".to_owned(),
                "A separate metadata-only removal can follow".to_owned(),
            ],
            vec!["The manager-owned application files are gone.".to_owned()],
        ),
        CopyState::Drift(code) => (
            "drift",
            Some(code),
            Vec::new(),
            vec!["Record the problem; no files change.".to_owned()],
            vec![
                "The installed copy differs from its receipt. Resolve the external change and check again.".to_owned(),
            ],
        ),
        CopyState::Unavailable(code) => (
            "unavailable",
            Some(code),
            Vec::new(),
            vec!["Record that the provider cannot be observed.".to_owned()],
            vec!["The provider is unavailable; absence has not been established.".to_owned()],
        ),
    };

    Ok(CheckPlan {
        installation_key: installation_key.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name,
        provider: installation.provider,
        profile: installation.profile,
        status: status.to_owned(),
        problem_code: problem_code.map(str::to_owned),
        missing_exports,
        effects,
        warnings,
    })
}

fn default_remove_mode() -> String {
    "remove".to_owned()
}

fn export_names(receipt: &Receipt) -> Vec<String> {
    receipt.exports.iter().map(|export| export.name.clone()).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    #[serde(default)]
    pub intake_key: Option<String>,
    pub remote: String,
    pub reference: String,
    pub native_id: String,
    pub arch: String,
    pub branch: String,
    pub commit: String,
    pub display_name: String,
    pub origin_label: String,
    pub location_label: String,
    pub bundle: bool,
    pub resolved_refs: Vec<String>,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

pub async fn plan_flatpak_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<FlatpakInstallPlan, PlanFailure> {
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let bundle = intent.mode.as_deref() == Some("bundle");
    #[cfg(feature = "flatpak")]
    {
        use crate::services::packages::flatpak;
        let capability = flatpak::capability();
        if !capability.available {
            return Err(PlanFailure::new(
                capability.reason_code.unwrap_or("provider_unavailable"),
                "the Flatpak user installation is unavailable",
            ));
        }
        let (remote, reference, commit, resolved, download_bytes, installed_bytes, source_label, intake_key) = if bundle
        {
            let intake_key = intent
                .intake_key
                .clone()
                .ok_or_else(|| PlanFailure::new("invalid_request", "the staged bundle reference is missing"))?;
            require_key(&intake_key)
                .map_err(|_| PlanFailure::new("invalid_request", "the staged bundle reference is invalid"))?;
            let staged = paths.staging_root(&intake_key).join("input");
            verify_staged_file(&staged)?;
            let inspected =
                flatpak::inspect_bundle(&staged).map_err(|error| PlanFailure::new(error.code, error.message))?;
            let parsed = flatpak::FlatpakRef::parse(&inspected.reference)
                .map_err(|error| PlanFailure::new(error.code, error.message))?;
            (
                "bundle".to_owned(),
                parsed.format(),
                inspected.commit.clone(),
                vec![inspected.reference.clone()],
                inspected.installed_size,
                inspected.installed_size,
                intent
                    .source_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| "Flatpak bundle".to_owned()),
                Some(intake_key),
            )
        } else {
            let remote = intent
                .flatpak_remote
                .as_deref()
                .ok_or_else(|| PlanFailure::new("invalid_request", "the Flatpak remote is missing"))?;
            let reference = intent
                .flatpak_ref
                .as_deref()
                .ok_or_else(|| PlanFailure::new("invalid_request", "the Flatpak reference is missing"))?;
            let known = flatpak::find_remote(remote)
                .map_err(|error| PlanFailure::new(error.code, error.message))?
                .ok_or_else(|| PlanFailure::new("unknown_remote", "the Flatpak remote is not configured"))?;
            if known.disabled {
                return Err(PlanFailure::new("remote_disabled", "the Flatpak remote is disabled"));
            }
            if !known.gpg_verify {
                return Err(PlanFailure::new(
                    "unsigned_remote",
                    "the Flatpak remote does not verify signatures",
                ));
            }
            let parsed =
                flatpak::FlatpakRef::parse(reference).map_err(|error| PlanFailure::new(error.code, error.message))?;
            if parsed.runtime {
                return Err(PlanFailure::new(
                    "invalid_ref",
                    "only Flatpak application refs can be installed",
                ));
            }
            if flatpak::observe(&parsed.format())
                .map_err(|error| PlanFailure::new(error.code, error.message))?
                .is_some()
            {
                return Err(PlanFailure::new(
                    "managed_elsewhere",
                    "this user ref is already installed outside the manager",
                ));
            }
            let resolved = flatpak::resolve_install(remote, &parsed.format())
                .map_err(|error| PlanFailure::new(error.code, error.message))?;
            let app = resolved
                .iter()
                .find(|operation| operation.reference == parsed.format() && !operation.runtime)
                .ok_or_else(|| {
                    PlanFailure::new("resolution_changed", "the remote no longer offers the reviewed app ref")
                })?;
            (
                remote.to_owned(),
                parsed.format(),
                app.commit.clone(),
                resolved.iter().map(|operation| operation.reference.clone()).collect(),
                resolved.iter().map(|operation| operation.download_size).sum(),
                resolved.iter().map(|operation| operation.installed_size).sum(),
                remote.to_owned(),
                None,
            )
        };
        if flatpak::observe(&reference)
            .map_err(|error| PlanFailure::new(error.code, error.message))?
            .is_some()
        {
            return Err(PlanFailure::new(
                "managed_elsewhere",
                "this user ref is already installed outside the manager",
            ));
        }
        let ownership = flatpak_ownership(&reference);
        if let Some(existing) = Installation::query()
            .filter(Installation::ownership_key.eq(&ownership))
            .filter(Installation::state.ne("removed"))
            .first()
            .await
            .map_err(database_failure)?
        {
            return Err(PlanFailure::new(
                "already_installed",
                format!("{} is already installed", existing.display_name),
            ));
        }
        if paths.app_dir(&installation_key).exists() {
            return Err(PlanFailure::new(
                "already_installed",
                "the reserved installation directory already exists",
            ));
        }
        let parsed =
            flatpak::FlatpakRef::parse(&reference).map_err(|error| PlanFailure::new(error.code, error.message))?;
        let display_name = parsed.name.rsplit('.').next().unwrap_or(&parsed.name).to_owned();
        Ok(FlatpakInstallPlan {
            installation_key: installation_key.clone(),
            operation_key: operation_key.to_owned(),
            intake_key,
            remote: remote.clone(),
            reference: parsed.format(),
            native_id: parsed.name.clone(),
            arch: parsed.arch.clone(),
            branch: parsed.branch.clone(),
            commit,
            display_name,
            origin_label: source_label,
            location_label: format!("apps/{installation_key}/"),
            bundle,
            resolved_refs: resolved,
            download_bytes,
            installed_bytes,
            source_key: intent.source_key.clone(),
            source_revision: intent.source_revision,
            effects: if bundle {
                vec![
                    "Install the exact user Flatpak ref from the reviewed bundle".to_owned(),
                    "Verify the bundle signature before deploying".to_owned(),
                    "Keep other branches, system copies and user data".to_owned(),
                ]
            } else {
                vec![
                    "Install the exact user Flatpak ref and its resolved runtime refs".to_owned(),
                    "Reject any operation outside the reviewed remote and ref set".to_owned(),
                    "Keep other branches, system copies and user data".to_owned(),
                ]
            },
            warnings: vec!["This is the user Flatpak installation, not a system installation.".to_owned()],
        })
    }
    #[cfg(not(feature = "flatpak"))]
    {
        let _ = (bundle, installation_key, paths, operation_key);
        Err(PlanFailure::new(
            "provider_unavailable",
            "this build does not include the Flatpak provider",
        ))
    }
}

#[cfg(feature = "flatpak")]
fn flatpak_ownership(reference: &str) -> String {
    sha256_hex(format!("flatpak\0user\0{reference}"))
}

#[cfg(feature = "flatpak")]
fn flatpak_receipt(installation: &Installation) -> Option<crate::services::library::Receipt> {
    let receipt = parse_stored_receipt(installation)?;
    match &receipt.locator {
        crate::services::library::Locator::Flatpak { scope, .. } if scope == "user" => Some(receipt),
        _ => None,
    }
}

#[cfg(feature = "flatpak")]
fn flatpak_locator(receipt: &crate::services::library::Receipt) -> Option<(&str, &str, &str)> {
    match &receipt.locator {
        crate::services::library::Locator::Flatpak {
            scope,
            reference,
            origin,
            commit,
        } if scope == "user" => Some((reference, origin, commit)),
        _ => None,
    }
}

#[cfg(feature = "flatpak")]
enum FlatpakState {
    Exact,
    Absent,
    Drift(&'static str),
    Unavailable(&'static str),
}

#[cfg(feature = "flatpak")]
fn inspect_flatpak(installation: &Installation) -> FlatpakState {
    use crate::services::packages::flatpak;
    let Some(receipt) = flatpak_receipt(installation) else {
        return FlatpakState::Drift("invalid_receipt");
    };
    let Some((reference, origin, commit)) = flatpak_locator(&receipt) else {
        return FlatpakState::Drift("invalid_locator");
    };
    match flatpak::observe(reference) {
        Ok(Some(installed)) if installed.commit == commit && installed.origin == origin => FlatpakState::Exact,
        Ok(Some(_)) => FlatpakState::Drift("external_drift"),
        Ok(None) => FlatpakState::Absent,
        Err(_) => FlatpakState::Unavailable("provider_unavailable"),
    }
}

#[cfg(feature = "flatpak")]
async fn apply_flatpak_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::flatpak;
    if plan.mode != "remove" {
        return Err(Failure::Known("invalid_mode".to_owned()));
    }
    let installation_key = plan.installation_key.clone();
    crate::services::library::ensure_private_dir(&paths.retired)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock =
        crate::services::library::app_lock(paths, &installation_key, true, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
            other => Failure::Known(format!("lock_failed:{other}")),
        })?;
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Err(Failure::Known("already_removed".to_owned()));
    }
    if installation.state != "installed" || installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let Some(receipt) = flatpak_receipt(&installation) else {
        return Err(Failure::Known("invalid_receipt".to_owned()));
    };
    let Some((reference, origin, commit)) = flatpak_locator(&receipt) else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let observed = flatpak::observe(reference).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let Some(observed) = observed else {
        return Err(Failure::Known("not_installed".to_owned()));
    };
    if observed.commit != commit || observed.origin != origin {
        return Err(Failure::Known("external_drift".to_owned()));
    }
    if flatpak::running(reference).map_err(|error| Failure::Known(error.code.to_owned()))? {
        return Err(Failure::Known("in_use".to_owned()));
    }
    let plan_revision = plan.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'installed' AND revision = {plan_revision}"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("changed".to_owned()));
    }
    if let Err(error) = flatpak::remove(reference) {
        restore_installed(&installation_key).await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    let app_dir = paths.app_dir(&installation_key);
    if app_dir.exists() {
        let retired = paths.retired.join(&plan.operation_key);
        if retired.exists() {
            let _ = fs::remove_dir_all(&retired);
        }
        if let Err(error) = rename_no_replace(&app_dir, &retired) {
            return Err(Failure::Unknown(format!("withdraw:{error}")));
        }
    }
    Ok(())
}

#[cfg(feature = "flatpak")]
async fn observe_flatpak_remove(plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    let Some(receipt) = flatpak_receipt(&installation) else {
        return Observation::Different;
    };
    let Some((reference, _, _)) = flatpak_locator(&receipt) else {
        return Observation::Different;
    };
    match crate::services::packages::flatpak::observe(reference) {
        Ok(None) => Observation::Absent,
        Ok(Some(_)) => Observation::Exact,
        Err(_) => Observation::Unknown,
    }
}

#[cfg(feature = "flatpak")]
async fn complete_flatpak_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("not_removing".to_owned()));
    }
    if let Some(receipt) = flatpak_receipt(&installation)
        && let Some((reference, _, _)) = flatpak_locator(&receipt)
        && crate::services::packages::flatpak::observe(reference)
            .map_err(|error| Failure::Known(error.code.to_owned()))?
            .is_some()
    {
        return Err(Failure::Known("still_installed".to_owned()));
    }
    let retired = paths.retired.join(&plan.operation_key);
    if retired.exists() {
        fs::remove_dir_all(&retired).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

#[cfg(feature = "flatpak")]
async fn apply_flatpak_check(installation_key: &str, revision: i64) -> Result<Observation, Failure> {
    let installation = load_installation(installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.revision != revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let (state, problem, observation) = match inspect_flatpak(&installation) {
        FlatpakState::Exact => ("installed", None, Observation::Exact),
        FlatpakState::Absent => ("needs_repair", Some("missing_ref"), Observation::Absent),
        FlatpakState::Drift(code) => ("needs_repair", Some(code), Observation::Different),
        FlatpakState::Unavailable(code) => ("needs_repair", Some(code), Observation::Unknown),
    };
    db::query!(
        "UPDATE installations SET state = {state}, problem_code = {problem},
         revision = CASE WHEN state <> {state} OR problem_code IS NOT {problem} THEN revision + 1 ELSE revision END,
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key}"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(observation)
}

#[cfg(feature = "flatpak")]
fn plan_flatpak_check(installation: &Installation) -> (String, Option<String>, Vec<String>, Vec<String>) {
    match inspect_flatpak(installation) {
        FlatpakState::Exact => (
            "exact".to_owned(),
            None,
            vec!["Record a fresh observation; no Flatpak refs change.".to_owned()],
            Vec::new(),
        ),
        FlatpakState::Absent => (
            "absent".to_owned(),
            Some("missing_ref".to_owned()),
            vec!["Record that the user ref is missing".to_owned()],
            vec!["The application is no longer installed in the user Flatpak installation.".to_owned()],
        ),
        FlatpakState::Drift(code) => (
            "drift".to_owned(),
            Some(code.to_owned()),
            vec!["Record the problem; no refs change.".to_owned()],
            vec!["The installed ref differs from its receipt. Resolve the change and check again.".to_owned()],
        ),
        FlatpakState::Unavailable(code) => (
            "unavailable".to_owned(),
            Some(code.to_owned()),
            vec!["Record that the provider cannot be observed.".to_owned()],
            vec!["The Flatpak provider is unavailable; absence has not been established.".to_owned()],
        ),
    }
}

#[cfg(feature = "flatpak")]
fn flatpak_plan_remove(installation: &Installation, plan: &RemovePlan) -> Result<(), PlanFailure> {
    if plan.mode != "remove" {
        return Err(PlanFailure::new("invalid_mode", "this removal mode is not available"));
    }
    match inspect_flatpak(installation) {
        FlatpakState::Exact => {}
        FlatpakState::Absent => {
            return Err(PlanFailure::new(
                "not_installed",
                "this user Flatpak ref is no longer installed",
            ));
        }
        FlatpakState::Drift(code) => {
            return Err(PlanFailure::new(
                code,
                "the installed Flatpak ref changed; check it before removing",
            ));
        }
        FlatpakState::Unavailable(code) => {
            return Err(PlanFailure::new(code, "the Flatpak provider is unavailable"));
        }
    }
    let Some(receipt) = flatpak_receipt(installation) else {
        return Err(PlanFailure::new("invalid_receipt", "the stored receipt is missing"));
    };
    let Some((reference, _, _)) = flatpak_locator(&receipt) else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the receipt has no user Flatpak locator",
        ));
    };
    if crate::services::packages::flatpak::running(reference)
        .map_err(|error| PlanFailure::new(error.code, error.message))?
    {
        return Err(PlanFailure::new(
            "in_use",
            "this Flatpak application is running; close it before removing",
        ));
    }
    Ok(())
}

#[cfg(feature = "flatpak")]
async fn apply_flatpak_install(paths: &DesktopPaths, plan: &FlatpakInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::flatpak;
    crate::services::library::ensure_private_dir(&paths.apps)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock =
        crate::services::library::app_lock(paths, &plan.installation_key, true, false).map_err(
            |error| match error {
                crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
                other => Failure::Known(format!("lock_failed:{other}")),
            },
        )?;
    if paths.app_dir(&plan.installation_key).exists() {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let ownership = flatpak_ownership(&plan.reference);
    if Installation::query()
        .filter(Installation::ownership_key.eq(&ownership))
        .filter(Installation::state.ne("removed"))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.origin_label,
        "remote": if plan.bundle { None } else { Some(plan.remote.clone()) },
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: ownership,
        app_key: sha256_hex(format!(
            "app\0flatpak\0{}\0{}\0{}",
            plan.native_id, plan.arch, plan.branch
        )),
        provider: FLATPAK_PROVIDER.to_owned(),
        profile: FLATPAK_PROFILE.to_owned(),
        native_id: plan.native_id.clone(),
        version: "unknown".to_owned(),
        arch: plan.arch.clone(),
        channel: plan.branch.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: sha256_hex(&plan.reference),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json: None,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;

    let installed = if plan.bundle {
        let staged = paths
            .staging_root(plan.intake_key.as_deref().unwrap_or_default())
            .join("input");
        flatpak::install_bundle(&staged)
    } else {
        flatpak::install_from_remote(&plan.remote, &plan.reference)
    };
    let installed = match installed {
        Ok(installed) => installed,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if installed.commit != plan.commit {
        let _ = flatpak::remove(&plan.reference);
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("commit_changed".to_owned()));
    }
    // Lab fault injection for the mid-apply kill test. Release builds ignore it.
    #[cfg(debug_assertions)]
    if let Ok(milliseconds) = std::env::var("AIO_S10_PAUSE_AFTER_TRANSACTION_MS")
        && let Ok(milliseconds) = milliseconds.parse::<u64>()
    {
        std::thread::sleep(std::time::Duration::from_millis(milliseconds.min(30_000)));
    }
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: FLATPAK_PROVIDER.to_owned(),
        profile: FLATPAK_PROFILE.to_owned(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: "unknown".to_owned(),
            arch: plan.arch.clone(),
            channel: plan.branch.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.origin_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: sha256_hex(&plan.reference),
        inventory_digest: None,
        locator: crate::services::library::Locator::Flatpak {
            scope: "user".to_owned(),
            reference: plan.reference.clone(),
            origin: installed.origin.clone(),
            commit: installed.commit.clone(),
        },
        exports: Vec::new(),
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Unknown(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Unknown("publication_failed".to_owned()));
    }
    Ok(())
}

#[cfg(feature = "flatpak")]
async fn observe_flatpak_install(plan: &FlatpakInstallPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    #[cfg(feature = "flatpak")]
    {
        use crate::services::packages::flatpak;
        if let Some(receipt) = parse_stored_receipt(&installation) {
            let crate::services::library::Locator::Flatpak { reference, commit, .. } = &receipt.locator else {
                return Observation::Different;
            };
            return match flatpak::observe(reference) {
                Ok(Some(installed)) if installed.commit == *commit => Observation::Exact,
                Ok(Some(_)) => Observation::Different,
                Ok(None) => Observation::Absent,
                Err(_) => Observation::Unknown,
            };
        }
        if installation.state != "pending" {
            return Observation::Different;
        }
        match flatpak::observe(&plan.reference) {
            Ok(Some(installed)) if installed.commit == plan.commit => Observation::Exact,
            Ok(Some(_)) => Observation::Different,
            Ok(None) => Observation::Absent,
            Err(_) => Observation::Unknown,
        }
    }
    #[cfg(not(feature = "flatpak"))]
    {
        Observation::Unknown
    }
}

#[cfg(feature = "flatpak")]
async fn complete_flatpak_install(paths: &DesktopPaths, plan: &FlatpakInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::flatpak;
    let app_dir = paths.app_dir(&plan.installation_key);
    let installation = load_installation(&plan.installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let observed = flatpak::observe(&plan.reference)
        .map_err(|error| Failure::Known(error.code.to_owned()))?
        .ok_or_else(|| Failure::Known("not_observed".to_owned()))?;
    if observed.commit != plan.commit {
        return Err(Failure::Known("commit_changed".to_owned()));
    }
    let (bytes, receipt) = match read_receipt_in(&app_dir) {
        Ok((bytes, receipt)) => (bytes, receipt),
        Err(_) => {
            crate::services::library::ensure_private_dir(&app_dir)
                .map_err(|error| Failure::Known(format!("storage:{error}")))?;
            let receipt = Receipt {
                receipt_version: 1,
                installation_key: plan.installation_key.clone(),
                operation_key: plan.operation_key.clone(),
                generation: 1,
                provider: FLATPAK_PROVIDER.to_owned(),
                profile: FLATPAK_PROFILE.to_owned(),
                identity: ReceiptIdentity {
                    native_id: plan.native_id.clone(),
                    version: "unknown".to_owned(),
                    arch: plan.arch.clone(),
                    channel: plan.branch.clone(),
                },
                origin: ReceiptOrigin {
                    kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
                    label: plan.origin_label.clone(),
                    source_key: plan.source_key.clone(),
                },
                artifact_pin: sha256_hex(&plan.reference),
                inventory_digest: None,
                locator: crate::services::library::Locator::Flatpak {
                    scope: "user".to_owned(),
                    reference: plan.reference.clone(),
                    origin: observed.origin.clone(),
                    commit: observed.commit.clone(),
                },
                exports: Vec::new(),
            };
            write_receipt_in(&app_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
            let bytes = crate::services::library::receipt_bytes(&receipt)
                .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
            (bytes, receipt)
        }
    };
    let digest = receipt_digest(&receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = COALESCE(installed_at, CURRENT_TIMESTAMP),
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

/// The real provider used by the desktop executor.
#[derive(Debug, Clone)]
pub struct AppImageProvider {
    pub paths: DesktopPaths,
    pub applications: PathBuf,
}

impl AppImageProvider {
    #[must_use]
    pub fn new(data_dir: impl Into<PathBuf>, applications: impl Into<PathBuf>) -> Self {
        Self {
            paths: DesktopPaths::from_data_dir(data_dir),
            applications: applications.into(),
        }
    }
}

fn log_plan_start(paths: &DesktopPaths, plan: &Plan) {
    let (key, line) = match plan.kind.as_str() {
        KIND_INSTALL => {
            if let Some(deb) = plan.deb.as_ref() {
                if deb.mode != "guest" {
                    return;
                }
                (
                    deb.operation_key.clone(),
                    "AIO PAC Manager: installing in the Ubuntu/Debian guest package manager…".to_owned(),
                )
            } else if let Some(rpm) = plan.dnf.as_ref() {
                if rpm.mode != "guest" {
                    return;
                }
                (
                    rpm.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: installing {} {} in the Fedora guest package manager…",
                        rpm.native_id, rpm.version
                    ),
                )
            } else if let Some(recipe) = plan.recipe.as_ref() {
                (
                    recipe.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: building {} {} in the disposable Arch builder…",
                        recipe.pkgbase, recipe.version
                    ),
                )
            } else if let Some(arch) = plan.pacman.as_ref() {
                if arch.mode != "guest" {
                    return;
                }
                (
                    arch.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: installing {} {} in the Arch guest package manager…",
                        arch.native_id, arch.version
                    ),
                )
            } else if let Some(alpine) = plan.apk.as_ref() {
                (
                    alpine.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: installing {} {} in the Alpine guest package manager…",
                        alpine.native_id, alpine.version
                    ),
                )
            } else if let Some(void) = plan.xbps.as_ref() {
                (
                    void.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: installing {} {} in the Void guest package manager…",
                        void.native_id, void.version
                    ),
                )
            } else if let Some(pkg) = plan.slackware.as_ref() {
                (
                    pkg.operation_key.clone(),
                    format!(
                        "AIO PAC Manager: installing {} {} in the Slackware guest package manager…",
                        pkg.native_id, pkg.version
                    ),
                )
            } else {
                #[cfg(feature = "flatpak")]
                if plan.flatpak.is_some() {
                    return;
                }
                (
                    plan.operation_key.clone(),
                    format!("AIO PAC Manager: installing {}…", plan.marker),
                )
            }
        }
        KIND_REMOVE => {
            let Some(remove) = plan.removal.as_ref() else {
                return;
            };
            if remove.provider == crate::services::packages::host::PROVIDER_NATIVE {
                return;
            }
            if remove.provider == crate::services::packages::guest::PROVIDER {
                (
                    remove.operation_key.clone(),
                    "AIO PAC Manager: removing the guest app container and derived image…".to_owned(),
                )
            } else {
                (
                    remove.operation_key.clone(),
                    format!("AIO PAC Manager: removing {}…", plan.marker),
                )
            }
        }
        KIND_CHECK => (
            plan.operation_key.clone(),
            format!("AIO PAC Manager: checking {}…", plan.marker),
        ),
        _ => return,
    };
    crate::services::operation_log::append_line(&paths.data_dir, &key, &line);
}

impl OperationProvider for AppImageProvider {
    async fn apply(&self, plan: &Plan) -> Result<Observation, Failure> {
        log_plan_start(&self.paths, plan);
        match plan.kind.as_str() {
            KIND_INSTALL => {
                if let Some(deb) = plan.deb.as_ref() {
                    apply_deb_install(&self.paths, deb).await?;
                    if deb.mode == "guest" {
                        publish_guest_export(
                            &self.paths,
                            &self.applications,
                            &deb.installation_key,
                            Some(&deb.entry_id),
                        )
                        .await?;
                    }
                    return Ok(Observation::Exact);
                }
                if let Some(rpm) = plan.dnf.as_ref() {
                    apply_rpm_install(&self.paths, rpm).await?;
                    if rpm.mode == "guest" {
                        publish_guest_export(
                            &self.paths,
                            &self.applications,
                            &rpm.installation_key,
                            Some(&rpm.entry_id),
                        )
                        .await?;
                    }
                    return Ok(Observation::Exact);
                }
                if let Some(recipe) = plan.recipe.as_ref() {
                    apply_recipe_install(&self.paths, recipe).await?;
                    publish_guest_export(&self.paths, &self.applications, &recipe.installation_key, None).await?;
                    return Ok(Observation::Exact);
                }
                if let Some(arch) = plan.pacman.as_ref() {
                    apply_pacman_install(&self.paths, arch).await?;
                    if arch.mode == "guest" {
                        publish_guest_export(
                            &self.paths,
                            &self.applications,
                            &arch.installation_key,
                            Some(&arch.entry_id),
                        )
                        .await?;
                    }
                    return Ok(Observation::Exact);
                }
                if let Some(alpine) = plan.apk.as_ref() {
                    apply_apk_install(&self.paths, alpine).await?;
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &alpine.installation_key,
                        Some(&alpine.entry_id),
                    )
                    .await?;
                    return Ok(Observation::Exact);
                }
                if let Some(void) = plan.xbps.as_ref() {
                    apply_xbps_install(&self.paths, void).await?;
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &void.installation_key,
                        Some(&void.entry_id),
                    )
                    .await?;
                    return Ok(Observation::Exact);
                }
                if let Some(pkg) = plan.slackware.as_ref() {
                    apply_slackware_install(&self.paths, pkg).await?;
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &pkg.installation_key,
                        Some(&pkg.entry_id),
                    )
                    .await?;
                    return Ok(Observation::Exact);
                }
                #[cfg(feature = "flatpak")]
                if let Some(flatpak) = plan.flatpak.as_ref() {
                    apply_flatpak_install(&self.paths, flatpak).await?;
                    return Ok(Observation::Exact);
                }
                if let Some(tar) = plan.tar.as_ref() {
                    apply_tar_install(&self.paths, &self.applications, tar).await?;
                } else {
                    let install = plan
                        .install
                        .as_ref()
                        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
                    apply_install(&self.paths, &self.applications, install).await?;
                }
                Ok(Observation::Exact)
            }
            KIND_REMOVE => {
                let remove = plan
                    .removal
                    .as_ref()
                    .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
                if remove.provider == crate::services::packages::guest::PROVIDER {
                    apply_guest_remove(&self.paths, &self.applications, remove).await?;
                    return Ok(Observation::Absent);
                }
                if remove.provider == crate::services::packages::host::PROVIDER_NATIVE {
                    apply_native_remove(&self.paths, remove).await?;
                    return Ok(Observation::Absent);
                }
                #[cfg(feature = "flatpak")]
                if remove.provider == FLATPAK_PROVIDER {
                    apply_flatpak_remove(&self.paths, remove).await?;
                    return Ok(Observation::Absent);
                }
                apply_remove(&self.paths, &self.applications, remove).await?;
                Ok(Observation::Absent)
            }
            KIND_CHECK => {
                let check = plan
                    .check
                    .as_ref()
                    .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
                if check.provider == crate::services::packages::guest::PROVIDER {
                    return apply_guest_check(&self.paths, &self.applications, check).await;
                }
                if check.provider == crate::services::packages::host::PROVIDER_NATIVE {
                    return apply_native_check(check).await;
                }
                #[cfg(feature = "flatpak")]
                if check.provider == FLATPAK_PROVIDER {
                    return apply_flatpak_check(&check.installation_key, check.revision).await;
                }
                apply_check(&self.paths, &self.applications, check).await
            }
            _ => Err(Failure::Known("unsupported_operation".to_owned())),
        }
    }

    async fn observe(&self, plan: &Plan) -> Observation {
        match plan.kind.as_str() {
            KIND_INSTALL => {
                if let Some(deb) = plan.deb.as_ref() {
                    return observe_deb_install(deb).await;
                }
                if let Some(rpm) = plan.dnf.as_ref() {
                    return observe_rpm_install(rpm).await;
                }
                if let Some(recipe) = plan.recipe.as_ref() {
                    return observe_recipe_install(recipe).await;
                }
                if let Some(arch) = plan.pacman.as_ref() {
                    return observe_pacman_install(arch).await;
                }
                if let Some(alpine) = plan.apk.as_ref() {
                    return observe_apk_install(alpine).await;
                }
                if let Some(void) = plan.xbps.as_ref() {
                    return observe_xbps_install(void).await;
                }
                if let Some(pkg) = plan.slackware.as_ref() {
                    return observe_slackware_install(pkg).await;
                }
                #[cfg(feature = "flatpak")]
                if let Some(flatpak) = plan.flatpak.as_ref() {
                    return observe_flatpak_install(flatpak).await;
                }
                if let Some(tar) = plan.tar.as_ref() {
                    observe_install_key(
                        &self.paths,
                        &self.applications,
                        &tar.installation_key,
                        &tar.operation_key,
                    )
                    .await
                } else if let Some(install) = plan.install.as_ref() {
                    observe_install_key(
                        &self.paths,
                        &self.applications,
                        &install.installation_key,
                        &install.operation_key,
                    )
                    .await
                } else {
                    Observation::Unknown
                }
            }
            KIND_REMOVE => match plan.removal.as_ref() {
                Some(remove) if remove.provider == crate::services::packages::guest::PROVIDER => {
                    observe_guest_remove(remove).await
                }
                Some(remove) if remove.provider == crate::services::packages::host::PROVIDER_NATIVE => {
                    observe_native_remove(remove).await
                }
                #[cfg(feature = "flatpak")]
                Some(remove) if remove.provider == FLATPAK_PROVIDER => observe_flatpak_remove(remove).await,
                Some(remove) => observe_remove(&self.paths, &self.applications, remove).await,
                None => Observation::Unknown,
            },
            KIND_CHECK => Observation::Exact,
            _ => Observation::Unknown,
        }
    }

    async fn complete(&self, plan: &Plan) -> Result<(), Failure> {
        if plan.kind == KIND_INSTALL {
            if let Some(deb) = plan.deb.as_ref() {
                complete_deb_install(&self.paths, deb).await?;
                if deb.mode == "guest" {
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &deb.installation_key,
                        Some(&deb.entry_id),
                    )
                    .await?;
                }
                return Ok(());
            }
            if let Some(rpm) = plan.dnf.as_ref() {
                complete_rpm_install(&self.paths, rpm).await?;
                if rpm.mode == "guest" {
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &rpm.installation_key,
                        Some(&rpm.entry_id),
                    )
                    .await?;
                }
                return Ok(());
            }
            if let Some(recipe) = plan.recipe.as_ref() {
                complete_recipe_install(recipe).await?;
                publish_guest_export(&self.paths, &self.applications, &recipe.installation_key, None).await?;
                return Ok(());
            }
            if let Some(arch) = plan.pacman.as_ref() {
                complete_pacman_install(&self.paths, arch).await?;
                if arch.mode == "guest" {
                    publish_guest_export(
                        &self.paths,
                        &self.applications,
                        &arch.installation_key,
                        Some(&arch.entry_id),
                    )
                    .await?;
                }
                return Ok(());
            }
            if let Some(alpine) = plan.apk.as_ref() {
                complete_apk_install(&self.paths, alpine).await?;
                publish_guest_export(
                    &self.paths,
                    &self.applications,
                    &alpine.installation_key,
                    Some(&alpine.entry_id),
                )
                .await?;
                return Ok(());
            }
            if let Some(void) = plan.xbps.as_ref() {
                complete_xbps_install(&self.paths, void).await?;
                publish_guest_export(
                    &self.paths,
                    &self.applications,
                    &void.installation_key,
                    Some(&void.entry_id),
                )
                .await?;
                return Ok(());
            }
            if let Some(pkg) = plan.slackware.as_ref() {
                complete_slackware_install(&self.paths, pkg).await?;
                publish_guest_export(
                    &self.paths,
                    &self.applications,
                    &pkg.installation_key,
                    Some(&pkg.entry_id),
                )
                .await?;
                return Ok(());
            }
            #[cfg(feature = "flatpak")]
            if let Some(flatpak) = plan.flatpak.as_ref() {
                complete_flatpak_install(&self.paths, flatpak).await?;
                return Ok(());
            }
            if let Some(tar) = plan.tar.as_ref() {
                complete_publication(&self.paths, &tar.installation_key, &tar.operation_key).await?;
            } else if let Some(install) = plan.install.as_ref() {
                complete_publication(&self.paths, &install.installation_key, &install.operation_key).await?;
            }
        } else if plan.kind == KIND_REMOVE
            && let Some(remove) = plan.removal.as_ref()
        {
            complete_remove(&self.paths, &self.applications, remove).await?;
        }
        Ok(())
    }

    async fn apply_source(&self, plan: &Plan) -> Result<Observation, Failure> {
        let source = plan
            .source
            .as_ref()
            .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
        Box::pin(crate::services::sources::apply_change(source)).await?;
        Ok(Observation::Exact)
    }

    async fn apply_catalog(&self, plan: &Plan) -> Result<Observation, Failure> {
        let catalog = plan
            .catalog
            .as_ref()
            .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
        Box::pin(crate::services::catalog::apply_sync(catalog)).await?;
        Ok(Observation::Exact)
    }

    async fn observe_catalog(&self, plan: &Plan) -> Observation {
        match plan.catalog.as_ref() {
            Some(catalog) => crate::services::catalog::observe_sync(catalog).await,
            None => Observation::Unknown,
        }
    }

    async fn observe_source(&self, plan: &Plan) -> Observation {
        match plan.source.as_ref() {
            Some(source) => crate::services::sources::observe_change(source).await,
            None => Observation::Unknown,
        }
    }

    async fn apply_directory(&self, plan: &Plan) -> Result<Observation, Failure> {
        if plan.directory.is_none() {
            return Err(Failure::Known("invalid_plan".to_owned()));
        }
        crate::services::directory::refresh()
            .await
            .map_err(|error| Failure::Known(error.code.to_owned()))?;
        Ok(Observation::Exact)
    }

    async fn observe_directory(&self, plan: &Plan) -> Observation {
        match plan.directory.as_ref() {
            Some(directory) => Box::pin(crate::services::directory::observe_sync(directory)).await,
            None => Observation::Unknown,
        }
    }

    async fn restore(&self, plan: &Plan) -> Result<(), Failure> {
        if plan.recipe.is_some() {
            let _ = crate::services::packages::guest::remove_owned(&plan.operation_key).await;
            let _ = std::fs::remove_dir_all(self.paths.staging_root(&plan.operation_key).join("builder"));
            return Ok(());
        }
        if plan.kind == KIND_REMOVE
            && let Some(remove) = plan.removal.as_ref()
            && remove.provider == crate::services::packages::host::PROVIDER_NATIVE
        {
            return restore_native_remove(remove).await;
        }
        if plan.kind == KIND_REMOVE
            && let Some(remove) = plan.removal.as_ref()
        {
            restore_remove(&self.paths, &self.applications, remove).await?;
        }
        if plan.kind == KIND_REMOVE
            && let Some(remove) = plan.removal.as_ref()
            && remove.provider == crate::services::packages::guest::PROVIDER
        {
            return restore_guest_remove(remove).await;
        }
        #[cfg(feature = "flatpak")]
        if plan.kind == KIND_INSTALL
            && let Some(flatpak) = plan.flatpak.as_ref()
            && let Ok(Some(installation)) = load_installation(&flatpak.installation_key).await
            && installation.state == "pending"
            && crate::services::packages::flatpak::observe(&flatpak.reference)
                .map(|observed| observed.is_none())
                .unwrap_or(false)
        {
            close_reservation(&flatpak.installation_key).await;
        }
        Ok(())
    }

    fn workspace(&self) -> Option<&Path> {
        Some(&self.paths.data_dir)
    }

    fn applications(&self) -> Option<&Path> {
        Some(&self.applications)
    }
}

async fn apply_install(paths: &DesktopPaths, applications: &Path, plan: &InstallPlan) -> Result<(), Failure> {
    if plan.provider != PROVIDER || plan.profile != PROFILE || plan.arch != host_arch() {
        return Err(Failure::Known("unsupported_platform".to_owned()));
    }
    crate::services::library::ensure_private_dir(&paths.apps)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock =
        crate::services::library::app_lock(paths, &plan.installation_key, true, false).map_err(
            |error| match error {
                crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
                other => Failure::Known(format!("lock_failed:{other}")),
            },
        )?;

    if paths.app_dir(&plan.installation_key).exists() {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let existing = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if existing.is_some() {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let ownership = ownership_key(&plan.native_id, &plan.arch);
    if Installation::query()
        .filter(Installation::ownership_key.eq(&ownership))
        .filter(Installation::state.ne("removed"))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }

    // I1: reserve the slot before any other effect.
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "sourceKey": plan.source_key,
    })
    .to_string();
    let update_binding_json = crate::services::updates::portable_binding_json(
        PROVIDER,
        PROFILE,
        plan.source_key.as_deref(),
        plan.source_revision,
        plan.offer_key.as_deref(),
        plan.offer_native_id.as_deref(),
        &plan.native_id,
        &plan.arch,
        plan.offer_channel.as_deref().unwrap_or(&plan.channel),
        &plan.source_sha256,
    )
    .await;
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: ownership.clone(),
        app_key: app_key(&plan.native_id, &plan.arch),
        provider: PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.channel.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;

    let result = stage_and_publish(paths, applications, plan).await;
    if let Err(failure) = &result {
        if paths.app_dir(&plan.installation_key).exists() {
            return match failure {
                Failure::Known(message) => Err(Failure::Unknown(message.clone())),
                Failure::Unknown(message) => Err(Failure::Unknown(message.clone())),
            };
        }
        discard_portable_entry(paths, &plan.operation_key);
        close_reservation(&plan.installation_key).await;
    }
    result
}

async fn apply_tar_install(paths: &DesktopPaths, applications: &Path, plan: &TarPlan) -> Result<(), Failure> {
    if plan.provider != TAR_PROVIDER || plan.profile != PROFILE || plan.arch != host_arch() {
        return Err(Failure::Known("unsupported_platform".to_owned()));
    }
    crate::services::library::ensure_private_dir(&paths.apps)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock =
        crate::services::library::app_lock(paths, &plan.installation_key, true, false).map_err(
            |error| match error {
                crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
                other => Failure::Known(format!("lock_failed:{other}")),
            },
        )?;
    if paths.app_dir(&plan.installation_key).exists() {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    if Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let ownership = ownership_key(&plan.native_id, &plan.arch);
    if Installation::query()
        .filter(Installation::ownership_key.eq(&ownership))
        .filter(Installation::state.ne("removed"))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .is_some()
    {
        return Err(Failure::Known("already_installed".to_owned()));
    }

    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "sourceKey": plan.source_key,
    })
    .to_string();
    let update_binding_json = crate::services::updates::portable_binding_json(
        TAR_PROVIDER,
        PROFILE,
        plan.source_key.as_deref(),
        plan.source_revision,
        plan.offer_key.as_deref(),
        plan.offer_native_id.as_deref(),
        &plan.native_id,
        &plan.arch,
        plan.offer_channel.as_deref().unwrap_or(&plan.channel),
        &plan.source_sha256,
    )
    .await;
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: ownership,
        app_key: app_key(&plan.native_id, &plan.arch),
        provider: TAR_PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.channel.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
        created_by_operation_key: plan.operation_key.clone(),
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
        update_binding_json,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;

    let result = stage_and_publish_tar(paths, applications, plan).await;
    if let Err(failure) = &result {
        if paths.app_dir(&plan.installation_key).exists() {
            return match failure {
                Failure::Known(message) => Err(Failure::Unknown(message.clone())),
                Failure::Unknown(message) => Err(Failure::Unknown(message.clone())),
            };
        }
        discard_portable_entry(paths, &plan.operation_key);
        close_reservation(&plan.installation_key).await;
    }
    result
}

async fn stage_and_publish_tar(paths: &DesktopPaths, applications: &Path, plan: &TarPlan) -> Result<(), Failure> {
    let staged = paths.staging_root(&plan.intake_key).join("input");
    if let Some(failure) = tar_family_refusal(&staged, &plan.source_label) {
        return Err(Failure::Known(failure.code.to_owned()));
    }
    let digest = crate::services::library::sha256_file(&staged)
        .map_err(|error| Failure::Known(format!("missing_input:{error}")))?;
    if digest != plan.source_sha256 {
        return Err(Failure::Known("input_changed".to_owned()));
    }
    let entry = plan
        .entry
        .as_deref()
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let work = paths.staging_root(&plan.intake_key).join("work");
    let inventory_bytes =
        fs::read(work.join("inventory.json")).map_err(|_| Failure::Known("input_expired".to_owned()))?;
    let inventory = crate::services::packages::archive::Inventory::parse(&inventory_bytes)
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if inventory.digest() != plan.inventory_digest || !inventory.paths.iter().any(|item| item.path == entry) {
        return Err(Failure::Known("input_changed".to_owned()));
    }
    let icon = if plan.has_icon {
        fs::read(work.join("icon.png")).ok()
    } else {
        None
    };
    let entry_path = format!("payload/{entry}");
    let spec = PublishSpec {
        installation_key: &plan.installation_key,
        operation_key: &plan.operation_key,
        provider: TAR_PROVIDER,
        profile: PROFILE,
        native_id: &plan.native_id,
        version: &plan.version,
        arch: &plan.arch,
        channel: &plan.channel,
        display_name: &plan.display_name,
        source_label: &plan.source_label,
        source_key: plan.source_key.as_deref(),
        artifact_pin: &plan.source_sha256,
        entry: &entry_path,
        working_dir: plan.working_dir.as_deref(),
        inventory_bytes: &inventory_bytes,
        icon: icon.as_deref(),
    };
    publish_portable(paths, applications, spec, |payload| {
        crate::services::packages::archive::extract(
            &staged,
            payload,
            plan.wrapper.as_deref(),
            &inventory,
            crate::services::packages::archive::ArchiveLimits::default(),
        )
        .map_err(|error| Failure::Known(error.code.to_owned()))
    })
    .await
}

async fn stage_and_publish(paths: &DesktopPaths, applications: &Path, plan: &InstallPlan) -> Result<(), Failure> {
    let staged = paths.staging_root(&plan.intake_key).join("input");
    let info = appimage::inspect(&staged).map_err(image_apply_failure)?;
    let icon = info.icon.filter(|bytes| bytes.len() <= ICON_LIMIT);
    let inventory = inventory_json(&plan.source_sha256, plan.source_size);
    let spec = PublishSpec {
        installation_key: &plan.installation_key,
        operation_key: &plan.operation_key,
        provider: PROVIDER,
        profile: PROFILE,
        native_id: &plan.native_id,
        version: &plan.version,
        arch: &plan.arch,
        channel: &plan.channel,
        display_name: &plan.display_name,
        source_label: &plan.source_label,
        source_key: plan.source_key.as_deref(),
        artifact_pin: &plan.source_sha256,
        entry: ENTRY,
        working_dir: None,
        inventory_bytes: inventory.as_bytes(),
        icon: icon.as_deref(),
    };
    publish_portable(paths, applications, spec, |payload| {
        let digest = copy_and_hash(&staged, &payload.join("app.AppImage"))?;
        if digest != plan.source_sha256 {
            return Err(Failure::Known("input_changed".to_owned()));
        }
        set_mode(&payload.join("app.AppImage"), 0o500).map_err(io_failure)
    })
    .await
}

struct PublishSpec<'a> {
    installation_key: &'a str,
    operation_key: &'a str,
    provider: &'a str,
    profile: &'a str,
    native_id: &'a str,
    version: &'a str,
    arch: &'a str,
    channel: &'a str,
    display_name: &'a str,
    source_label: &'a str,
    source_key: Option<&'a str>,
    artifact_pin: &'a str,
    entry: &'a str,
    working_dir: Option<&'a str>,
    inventory_bytes: &'a [u8],
    icon: Option<&'a [u8]>,
}

async fn publish_portable<F>(
    paths: &DesktopPaths,
    applications: &Path,
    spec: PublishSpec<'_>,
    populate: F,
) -> Result<(), Failure>
where
    F: FnOnce(&Path) -> Result<(), Failure>,
{
    discard_portable_entry(paths, spec.operation_key);
    let entry_dir = paths.staging_root(spec.operation_key).join("entry");
    let payload = entry_dir.join("payload");
    fs::create_dir_all(&payload).map_err(io_failure)?;
    set_mode(&entry_dir, 0o700).map_err(io_failure)?;
    set_mode(&payload, 0o700).map_err(io_failure)?;
    populate(&payload)?;

    if let Some(icon) = spec.icon {
        write_private(&entry_dir.join("icon.png"), icon, 0o600)?;
    }
    let app_dir = paths.app_dir(spec.installation_key);
    let manager = manager_executable();
    let icon_field = if spec.icon.is_some() {
        app_dir.join("icon.png").to_string_lossy().into_owned()
    } else {
        GENERIC_ICON.to_owned()
    };
    let entry_text = desktop_entry(spec.display_name, &manager, spec.installation_key, &icon_field, None)?;
    write_private(&entry_dir.join("launch.desktop"), entry_text.as_bytes(), 0o600)?;
    write_private(&entry_dir.join("inventory.json"), spec.inventory_bytes, 0o600)?;
    let inventory_digest = sha256_hex(spec.inventory_bytes);

    let export_name = export_name(spec.installation_key);
    let export_digest = sha256_hex(entry_text.as_bytes());
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: spec.installation_key.to_owned(),
        operation_key: spec.operation_key.to_owned(),
        generation: 1,
        provider: spec.provider.to_owned(),
        profile: spec.profile.to_owned(),
        identity: ReceiptIdentity {
            native_id: spec.native_id.to_owned(),
            version: spec.version.to_owned(),
            arch: spec.arch.to_owned(),
            channel: spec.channel.to_owned(),
        },
        origin: ReceiptOrigin {
            kind: if spec.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: spec.source_label.to_owned(),
            source_key: spec.source_key.map(str::to_owned),
        },
        artifact_pin: spec.artifact_pin.to_owned(),
        inventory_digest: Some(inventory_digest),
        locator: crate::services::library::Locator::Portable {
            entry: spec.entry.to_owned(),
            working_dir: spec.working_dir.map(str::to_owned),
        },
        exports: vec![ReceiptExport {
            kind: "desktop".to_owned(),
            name: export_name.clone(),
            digest: export_digest,
        }],
    };
    write_receipt_in(&entry_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    sync_dir(&entry_dir).map_err(io_failure)?;
    sync_dir(&payload).map_err(io_failure)?;
    verify_inventory(&entry_dir, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;

    rename_no_replace(&entry_dir, &app_dir).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("publish:{error}"))
        }
    })?;
    sync_dir(&paths.apps).map_err(io_failure)?;
    publish_export(applications, &export_name, entry_text.as_bytes()).await
}

async fn publish_export(applications: &Path, name: &str, bytes: &[u8]) -> Result<(), Failure> {
    fs::create_dir_all(applications).map_err(io_failure)?;
    let temp = applications.join(format!(".{name}.{}.tmp", &generate_key()[..8]));
    write_private(&temp, bytes, 0o600)?;
    let target = applications.join(name);
    let outcome = match fs::hard_link(&temp, &target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(Failure::Unknown("export_conflict".to_owned()))
        }
        Err(error) => Err(Failure::Unknown(format!("export_publish:{error}"))),
    };
    let _ = fs::remove_file(&temp);
    sync_dir(applications).map_err(io_failure)?;
    outcome
}

/// Export a managed desktop entry for a guest application and bind it into the receipt.
async fn publish_guest_export(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    desktop_path: Option<&str>,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation = load_installation(installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state != "installed" || installation.provider != guest::PROVIDER {
        return Ok(());
    }
    let mut receipt =
        parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let app_dir = paths.app_dir(installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    if receipt.exports.len() == 1 && receipt.exports[0].kind == "desktop" {
        let export = &receipt.exports[0];
        let launcher = fs::read(app_dir.join("launch.desktop")).ok();
        let exported = crate::services::library::sha256_file(&applications.join(&export.name)).ok();
        if launcher.as_deref().map(sha256_hex).as_deref() == Some(export.digest.as_str())
            && exported.as_deref() == Some(export.digest.as_str())
        {
            return Ok(());
        }
    }
    let mut mime_types: Option<String> = None;
    if let Some(desktop_path) = desktop_path.filter(|path| path.starts_with('/'))
        && let crate::services::library::Locator::Guest { image_id, .. } = &receipt.locator
        && let Ok(output) = guest::run_once(
            image_id,
            vec!["/bin/cat".to_owned(), desktop_path.to_owned()],
            std::time::Duration::from_secs(15),
        )
        .await
        && output.code == Some(0)
    {
        let mut values = Vec::new();
        for line in output.stdout.lines() {
            let Some(rest) = line.trim().strip_prefix("MimeType=") else {
                continue;
            };
            for item in rest.split(';') {
                let item = item.trim();
                if !item.is_empty()
                    && item.len() <= 128
                    && item
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '-' | '/'))
                    && !values.contains(&item.to_owned())
                {
                    values.push(item.to_owned());
                }
            }
        }
        if !values.is_empty() {
            mime_types = Some(format!("{};", values.join(";")));
        }
    }
    let entry_text = desktop_entry(
        &installation.display_name,
        &manager_executable(),
        installation_key,
        GENERIC_ICON,
        mime_types.as_deref(),
    )?;
    let launcher = app_dir.join("launch.desktop");
    let launcher_matches = fs::read(&launcher).is_ok_and(|bytes| bytes == entry_text.as_bytes());
    if !launcher_matches {
        let temp = app_dir.join(format!(".launch-{}.tmp", &generate_key()[..8]));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(io_failure)?;
        file.write_all(entry_text.as_bytes()).map_err(io_failure)?;
        file.sync_all().map_err(io_failure)?;
        drop(file);
        fs::rename(&temp, &launcher).map_err(io_failure)?;
        sync_dir(&app_dir).map_err(io_failure)?;
    }
    let name = export_name(installation_key);
    let digest = sha256_hex(entry_text.as_bytes());
    let export_path = applications.join(&name);
    if export_path.exists() {
        let observed = crate::services::library::sha256_file(&export_path)
            .map_err(|_| Failure::Known("invalid_export".to_owned()))?;
        if observed != digest {
            return Err(Failure::Known("changed_export".to_owned()));
        }
    } else {
        publish_export(applications, &name, entry_text.as_bytes()).await?;
    }
    let desired = ReceiptExport {
        kind: "desktop".to_owned(),
        name,
        digest,
    };
    if receipt.exports.len() != 1
        || receipt.exports[0].kind != desired.kind
        || receipt.exports[0].name != desired.name
        || receipt.exports[0].digest != desired.digest
    {
        receipt.exports = vec![desired.clone()];
        let bytes = crate::services::library::receipt_bytes(&receipt)
            .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
        let receipt_digest_value = sha256_hex(&bytes);
        let temp = app_dir.join(format!(".manifest-{}.tmp", &generate_key()[..12]));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(io_failure)?;
        file.write_all(&bytes).map_err(io_failure)?;
        file.sync_all().map_err(io_failure)?;
        drop(file);
        fs::rename(&temp, app_dir.join("manifest.json")).map_err(io_failure)?;
        sync_dir(&app_dir).map_err(io_failure)?;
        let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
        let locator_json =
            serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
        let installation_key = installation_key.to_owned();
        db::query!(
            "UPDATE installations SET receipt_json = {receipt_json}, receipt_digest = {receipt_digest_value},
             locator_json = {locator_json}, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {installation_key} AND state = 'installed'"
        )
        .update()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    }
    Ok(())
}

async fn complete_publication(
    paths: &DesktopPaths,
    installation_key: &str,
    operation_key: &str,
) -> Result<(), Failure> {
    let app_dir = paths.app_dir(installation_key);
    let (bytes, receipt) = read_receipt_in(&app_dir).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    if receipt.installation_key != installation_key || receipt.operation_key != operation_key {
        return Err(Failure::Known("receipt_mismatch".to_owned()));
    }
    let digest = receipt_digest(&receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    verify_inventory(&app_dir, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;
    let entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return Err(Failure::Known("invalid_locator".to_owned())),
    };
    require_executable(&app_dir.join(entry))?;
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;

    let installation_key = installation_key.to_owned();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = CASE WHEN state = 'pending' THEN revision + 1 ELSE revision END,
         locator_json = {locator_json}, receipt_json = {receipt_json}, receipt_digest = {digest},
         installed_at = COALESCE(installed_at, CURRENT_TIMESTAMP), last_observed_at = CURRENT_TIMESTAMP,
         problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state IN ('pending','installed')"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("not_installed".to_owned()));
    }
    discard_portable_entry(paths, operation_key);
    Ok(())
}

fn discard_portable_entry(paths: &DesktopPaths, operation_key: &str) {
    let staging = paths.staging_root(operation_key);
    let _ = fs::remove_dir_all(staging.join("entry"));
    let _ = fs::remove_dir(staging);
}

async fn observe_native_install(installation_key: &str, native_id: &str, version: &str, arch: &str) -> Observation {
    use crate::services::packages::host;
    let Ok(Some(installation)) = load_installation(installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(manager) = host::detect() else {
        return Observation::Unknown;
    };
    match host::query(&manager, native_id).await {
        Ok(Some(observed)) if observed.version == version && observed.arch == arch => Observation::Exact,
        Ok(Some(_)) => Observation::Different,
        Ok(None) => Observation::Absent,
        Err(_) => Observation::Unknown,
    }
}

async fn plan_native_removal(
    installation: &Installation,
    operation_key: &str,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    use crate::services::packages::host;
    if mode != "remove" {
        return Err(PlanFailure::new("invalid_mode", "this removal mode is not available"));
    }
    if installation.state != "installed" {
        return Err(PlanFailure::new(
            "not_installed",
            "only a fully installed host package can be removed",
        ));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let crate::services::library::Locator::Native {
        manager,
        package,
        version,
        arch,
        ..
    } = &receipt.locator
    else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a native package",
        ));
    };
    let host_manager = host::detect()
        .ok_or_else(|| PlanFailure::new("host_manager_changed", "the host package manager is not available"))?;
    if host_manager.id() != manager {
        return Err(PlanFailure::new(
            "host_manager_changed",
            "the host package manager changed since this app was installed",
        ));
    }
    match host::query(&host_manager, package).await {
        Ok(Some(installed)) if installed.version == *version && installed.arch == *arch => {}
        Ok(Some(_)) => {
            return Err(PlanFailure::new(
                "changed",
                "the installed host package changed; check it before removing",
            ));
        }
        Ok(None) => {
            return Err(PlanFailure::new("not_installed", "the host package is not installed"));
        }
        Err(error) => return Err(PlanFailure::new(error.code, error.message)),
    }
    Ok(RemovePlan {
        installation_key: installation.public_key.clone(),
        operation_key: operation_key.to_owned(),
        mode: mode.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        version: installation.version.clone(),
        location_label: format!("Host {} package · {package}", host_manager.id()),
        retained_data_label: "User data and configuration are kept".to_owned(),
        exports: Vec::new(),
        effects: vec![
            format!("Remove {package} with the host {} package manager", host_manager.id()),
            "Remove the manager's installation record".to_owned(),
        ],
        warnings: vec![
            "This modifies host system packages and may affect other applications.".to_owned(),
            "Dependencies installed for it may remain.".to_owned(),
        ],
    })
}

async fn apply_native_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "installed" || installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let crate::services::library::Locator::Native {
        manager,
        package,
        version,
        arch,
        ..
    } = &receipt.locator
    else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let host_manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if host_manager.id() != manager {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    match host::query(&host_manager, package).await {
        Ok(Some(installed)) if installed.version == *version && installed.arch == *arch => {}
        _ => return Err(Failure::Known("not_installed".to_owned())),
    }
    let plan_revision = plan.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'installed' AND revision = {plan_revision}"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("changed".to_owned()));
    }
    let log_path = crate::services::operation_log::prepare(&paths.data_dir, &plan.operation_key).ok();
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        &format!("AIO PAC Manager: removing {package} with host {}", host_manager.id()),
    );
    let auth_marker = authorization_marker(paths, &plan.operation_key);
    if let Some(parent) = auth_marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&auth_marker);
    let watcher = watch_authorization(plan.operation_key.clone(), auth_marker.clone(), "remove");
    let removed = host::remove(&host_manager, package, Some(&auth_marker), log_path.as_deref()).await;
    watcher.abort();
    let _ = fs::remove_file(&auth_marker);
    if let Err(error) = removed {
        crate::services::operation_log::append_line(
            &paths.data_dir,
            &plan.operation_key,
            &format!("AIO PAC Manager: host package manager failed ({})", error.code),
        );
        restore_installed(&installation_key).await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    let app_dir = paths.app_dir(&installation_key);
    if let Err(error) = fs::remove_dir_all(&app_dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(installation = %installation_key, kind = ?error.kind(), "native manifest cleanup failed");
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn observe_native_remove(plan: &RemovePlan) -> Observation {
    use crate::services::packages::host;
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = parse_stored_receipt(&installation) else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Native { package, .. } = &receipt.locator else {
        return Observation::Different;
    };
    let Some(manager) = host::detect() else {
        return Observation::Unknown;
    };
    match host::query(&manager, package).await {
        Ok(Some(_)) => Observation::Different,
        Ok(None) => Observation::Absent,
        Err(_) => Observation::Unknown,
    }
}

async fn restore_native_remove(plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("restore_unsafe".to_owned()));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let crate::services::library::Locator::Native {
        package, version, arch, ..
    } = &receipt.locator
    else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let Some(manager) = host::detect() else {
        return Err(Failure::Known("restore_unsafe".to_owned()));
    };
    match host::query(&manager, package).await {
        Ok(Some(installed)) if installed.version == *version && installed.arch == *arch => {}
        _ => return Err(Failure::Known("restore_unsafe".to_owned())),
    }
    db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = 'interrupted_removal',
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn complete_native_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("not_removing".to_owned()));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let crate::services::library::Locator::Native { package, .. } = &receipt.locator else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if host::query(&manager, package)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
        .is_some()
    {
        return Err(Failure::Known("absence_unproven".to_owned()));
    }
    let app_dir = paths.app_dir(&installation_key);
    if app_dir.exists() {
        fs::remove_dir_all(&app_dir).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn plan_native_check(installation: &Installation) -> Result<CheckPlan, PlanFailure> {
    use crate::services::packages::host;
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let crate::services::library::Locator::Native {
        manager,
        package,
        version,
        arch,
        executable,
        ..
    } = &receipt.locator
    else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a native package",
        ));
    };
    let host_manager = host::detect()
        .ok_or_else(|| PlanFailure::new("host_manager_changed", "the host package manager is not available"))?;
    let (status, problem_code, warnings) = if host_manager.id() != manager {
        (
            "unavailable",
            Some("host_manager_changed"),
            vec!["The host package manager changed since this app was installed.".to_owned()],
        )
    } else {
        match host::query(&host_manager, package).await {
            Ok(Some(observed))
                if observed.version == *version
                    && observed.arch == *arch
                    && executable
                        .first()
                        .is_some_and(|path| std::path::Path::new(path).exists()) =>
            {
                ("exact", None, Vec::new())
            }
            Ok(Some(_)) => (
                "needs_repair",
                Some("missing_entry"),
                vec!["The host package or its recorded executable no longer matches the receipt.".to_owned()],
            ),
            Ok(None) => (
                "needs_repair",
                Some("missing_package"),
                vec!["The host package is no longer installed.".to_owned()],
            ),
            Err(error) => ("unavailable", Some(error.code), vec![error.message]),
        }
    };
    Ok(CheckPlan {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        status: status.to_owned(),
        problem_code: problem_code.map(str::to_owned),
        missing_exports: Vec::new(),
        effects: vec!["Read the host package database and executable without changing them".to_owned()],
        warnings,
    })
}

async fn apply_native_check(plan: &CheckPlan) -> Result<Observation, Failure> {
    match load_installation(&plan.installation_key).await {
        Ok(Some(installation)) => {
            let check = plan_native_check(&installation)
                .await
                .map_err(|error| Failure::Known(error.code.to_owned()))?;
            if check.status == "exact" {
                Ok(Observation::Exact)
            } else {
                let code = check.problem_code.unwrap_or_else(|| "needs_repair".to_owned());
                let installation_key = plan.installation_key.clone();
                db::query!(
                    "UPDATE installations SET state = 'needs_repair', problem_code = {code},
                     last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                     WHERE public_key = {installation_key}"
                )
                .update()
                .await
                .map_err(|error| Failure::Known(format!("database:{error}")))?;
                Ok(Observation::Different)
            }
        }
        _ => Ok(Observation::Unknown),
    }
}

async fn plan_guest_removal(
    installation: &Installation,
    operation_key: &str,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    use crate::services::packages::guest;
    if mode != "remove" {
        return Err(PlanFailure::new("invalid_mode", "this removal mode is not available"));
    }
    if installation.state != "installed" {
        return Err(PlanFailure::new(
            "not_installed",
            "only a fully installed guest app can be removed",
        ));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        ..
    } = &receipt.locator
    else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a guest image",
        ));
    };
    let profile = guest::profile_by_digest(profile_digest).ok_or_else(|| {
        PlanFailure::new(
            "profile_changed",
            "the guest profile changed since this app was installed",
        )
    })?;
    let labels = guest::labels_for(profile, &receipt.operation_key, &installation.public_key, "installed");
    guest::verify_image(image_id, image_id, &labels)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    Ok(RemovePlan {
        installation_key: installation.public_key.clone(),
        operation_key: operation_key.to_owned(),
        mode: mode.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        version: installation.version.clone(),
        location_label: format!("guest image · {}", installation.channel),
        retained_data_label: "The private app home and the shared base layers are kept".to_owned(),
        exports: export_names(&receipt),
        effects: vec![
            "Remove exactly this derived guest image".to_owned(),
            "Remove the managed desktop menu entry".to_owned(),
            "Keep the shared base image, other installations and the private app home".to_owned(),
        ],
        warnings: Vec::new(),
    })
}

async fn apply_guest_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "installed" || installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        ..
    } = &receipt.locator
    else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let profile =
        guest::profile_by_digest(profile_digest).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let labels = guest::labels_for(profile, &receipt.operation_key, &installation_key, "installed");
    guest::verify_image(image_id, image_id, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let updated = db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'installed' AND revision = {plan.revision}"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("changed".to_owned()));
    }
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: stopping and removing the guest app container…",
    );
    if let Err(error) = guest::remove_app_container(&installation_key).await {
        let code = error.code.to_owned();
        let _ = db::query!(
            "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = {code},
             updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key} AND state = 'removing'"
        )
        .update()
        .await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: removing the derived guest image…",
    );
    if let Err(error) = guest::remove_image(image_id, &installation_key).await {
        let code = error.code.to_owned();
        let _ = db::query!(
            "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = {code},
             updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key} AND state = 'removing'"
        )
        .update()
        .await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    let exports = match export_paths(applications, &receipt) {
        Ok(paths) => paths,
        Err(code) => {
            let code = code.to_owned();
            let _ = db::query!(
                "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = {code},
                 updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key} AND state = 'removing'"
            )
            .update()
            .await;
            return Err(Failure::Known(code));
        }
    };
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: withdrawing desktop entries and the installation record…",
    );
    for path in &exports {
        if let Err(error) = fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            let _ = db::query!(
                "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = 'withdraw_export',
                 updated_at = CURRENT_TIMESTAMP WHERE public_key = {installation_key} AND state = 'removing'"
            )
            .update()
            .await;
            return Err(Failure::Known("withdraw_export".to_owned()));
        }
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if let Err(error) = fs::remove_dir_all(paths.apps.join(&installation_key))
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(installation = %installation_key, kind = ?error.kind(), "guest manifest cleanup failed");
    }
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: guest removal complete.",
    );
    Ok(())
}

async fn observe_guest_remove(plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = parse_stored_receipt(&installation) else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = &receipt.locator else {
        return Observation::Different;
    };
    if crate::services::packages::guest::image_exists(image_id).await {
        Observation::Different
    } else {
        Observation::Absent
    }
}

async fn restore_guest_remove(plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("restore_unsafe".to_owned()));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        ..
    } = &receipt.locator
    else {
        return Err(Failure::Known("invalid_locator".to_owned()));
    };
    let profile =
        guest::profile_by_digest(profile_digest).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let labels = guest::labels_for(profile, &receipt.operation_key, &installation_key, "installed");
    guest::verify_image(image_id, image_id, &labels)
        .await
        .map_err(|_| Failure::Known("restore_unsafe".to_owned()))?;
    db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = 'interrupted_removal',
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn observe_guest_entry(
    image_id: &str,
    profile: &crate::services::packages::guest::GuestProfile,
    installation: &Installation,
    executable: &[String],
) -> bool {
    use crate::services::packages::{apk, apt, dnf, pacman, xbps};
    fn matches_version(
        version: &str,
        arch: &str,
        files: &[String],
        installation: &Installation,
        executable: &[String],
    ) -> bool {
        version == installation.version
            && arch == installation.arch
            && executable
                .first()
                .is_some_and(|path| files.iter().any(|file| file == path))
    }
    let executable = executable.to_vec();
    match profile.family.as_str() {
        "ubuntu" | "debian" => match apt::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.architecture,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        "fedora" => match dnf::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => {
                let version = match observed.epoch {
                    Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                    None => format!("{}-{}", observed.version, observed.release),
                };
                matches_version(&version, &observed.arch, &observed.files, installation, &executable)
            }
            Err(_) => false,
        },
        "arch" => match pacman::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => {
                let version = match observed.epoch {
                    Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                    None => format!("{}-{}", observed.version, observed.release),
                };
                matches_version(&version, &observed.arch, &observed.files, installation, &executable)
            }
            Err(_) => false,
        },
        "alpine" => match apk::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.arch,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        "void" => match xbps::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.arch,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        _ => false,
    }
}

async fn plan_guest_check(
    paths: &DesktopPaths,
    applications: &Path,
    installation: &Installation,
) -> Result<CheckPlan, PlanFailure> {
    use crate::services::packages::guest;
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        executable,
        ..
    } = &receipt.locator
    else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a guest image",
        ));
    };
    let profile = guest::profile_by_digest(profile_digest).ok_or_else(|| {
        PlanFailure::new(
            "profile_changed",
            "the guest profile changed since this app was installed",
        )
    })?;
    let labels = guest::labels_for(profile, &receipt.operation_key, &installation.public_key, "installed");
    let mut status = "exact".to_owned();
    let mut problem_code = None;
    let mut warnings = Vec::new();
    let mut missing_exports = Vec::new();
    match guest::verify_image(image_id, image_id, &labels).await {
        Ok(_) if observe_guest_entry(image_id, profile, installation, executable).await => {}
        Ok(_) => {
            status = "needs_repair".to_owned();
            problem_code = Some("missing_entry".to_owned());
            warnings.push("The recorded executable is no longer present in the guest image.".to_owned());
        }
        Err(_) => {
            status = "needs_repair".to_owned();
            problem_code = Some("missing_image".to_owned());
            warnings.push("The derived guest image is missing.".to_owned());
        }
    }
    if status == "exact" {
        for export in &receipt.exports {
            let path = applications.join(&export.name);
            let matches = fs::read(&path).is_ok_and(|bytes| sha256_hex(&bytes) == export.digest);
            if !matches {
                missing_exports.push(export.name.clone());
            }
        }
        if !missing_exports.is_empty() {
            let launcher_ok =
                fs::read(paths.app_dir(&installation.public_key).join("launch.desktop")).is_ok_and(|bytes| {
                    let digest = sha256_hex(&bytes);
                    missing_exports.iter().all(|name| {
                        receipt
                            .exports
                            .iter()
                            .any(|export| &export.name == name && export.digest == digest)
                    })
                });
            if launcher_ok {
                status = "needs_repair".to_owned();
                problem_code = Some("missing_export".to_owned());
                warnings.push("The managed desktop menu entry is missing and can be republished.".to_owned());
            } else {
                missing_exports.clear();
                status = "needs_repair".to_owned();
                problem_code = Some("missing_entry".to_owned());
                warnings.push("The managed launcher metadata is missing.".to_owned());
            }
        }
    }
    Ok(CheckPlan {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        status,
        problem_code,
        missing_exports,
        effects: vec![
            "Read the guest image, installed package database and desktop entry without changing them".to_owned(),
        ],
        warnings,
    })
}

async fn apply_guest_check(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &CheckPlan,
) -> Result<Observation, Failure> {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Ok(Observation::Unknown);
    };
    let check = plan_guest_check(paths, applications, &installation)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if check.status == "exact" {
        return Ok(Observation::Exact);
    }
    if check.problem_code.as_deref() == Some("missing_export") && !check.missing_exports.is_empty() {
        let receipt =
            parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
        let launcher = fs::read(paths.app_dir(&installation.public_key).join("launch.desktop"))
            .map_err(|_| Failure::Known("missing_launcher".to_owned()))?;
        for name in check.missing_exports {
            let expected = receipt
                .exports
                .iter()
                .find(|export| export.name == name)
                .ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
            if sha256_hex(&launcher) != expected.digest {
                return Err(Failure::Known("changed_launcher".to_owned()));
            }
            publish_export(applications, &name, &launcher).await?;
        }
        let installation_key = plan.installation_key.clone();
        db::query!(
            "UPDATE installations SET state = 'installed', problem_code = NULL,
             revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
             last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {installation_key}"
        )
        .update()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
        return Ok(Observation::Exact);
    }
    let code = check.problem_code.unwrap_or_else(|| "needs_repair".to_owned());
    let installation_key = plan.installation_key.clone();
    db::query!(
        "UPDATE installations SET state = 'needs_repair', problem_code = {code},
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key}"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(Observation::Different)
}

async fn apply_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    let installation_key = plan.installation_key.clone();
    crate::services::library::ensure_private_dir(&paths.retired)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock =
        crate::services::library::app_lock(paths, &installation_key, true, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
            other => Failure::Known(format!("lock_failed:{other}")),
        })?;
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Err(Failure::Known("already_removed".to_owned()));
    }
    if installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let missing_entry = plan.mode == "missing_entry";
    if missing_entry {
        if installation.state != "needs_repair" || installation.problem_code.as_deref() != Some("missing_entry") {
            return Err(Failure::Known("not_missing".to_owned()));
        }
        let entry_exists = parse_stored_receipt(&installation)
            .and_then(|receipt| match &receipt.locator {
                crate::services::library::Locator::Portable { entry, .. } => {
                    Some(paths.app_dir(&installation_key).join(entry).exists())
                }
                _ => None,
            })
            .unwrap_or(true);
        if entry_exists {
            return Err(Failure::Known("not_missing".to_owned()));
        }
    } else {
        if installation.state != "installed" {
            return Err(Failure::Known("not_installed".to_owned()));
        }
        verify_installed_files(paths, applications, &installation_key, &installation)
            .await
            .map_err(|code| Failure::Known(code.to_owned()))?;
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let app_dir = paths.app_dir(&installation_key);
    if app_dir.is_dir() {
        verify_owned_tree(&app_dir, &receipt, !missing_entry).map_err(|code| Failure::Known(code.to_owned()))?;
    }
    let exports = export_paths(applications, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;

    // Commit the withdrawal intent before touching the tree.
    let updated = if missing_entry {
        db::query!(
            "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {installation_key} AND state = 'needs_repair' AND problem_code = 'missing_entry' AND revision = {plan.revision}"
        )
        .update()
        .await
    } else {
        db::query!(
            "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {installation_key} AND state = 'installed' AND revision = {plan.revision}"
        )
        .update()
        .await
    }
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("changed".to_owned()));
    }

    let retired = paths.retired.join(&plan.operation_key);
    if retired.exists() {
        restore_installed(&installation_key).await;
        return Err(Failure::Unknown("retired_exists".to_owned()));
    }
    if app_dir.exists()
        && let Err(error) = rename_no_replace(&app_dir, &retired)
    {
        restore_installed(&installation_key).await;
        return Err(Failure::Known(format!("withdraw:{error}")));
    }
    for path in &exports {
        if let Err(error) = fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            if retired.exists() {
                let _ = rename_no_replace(&retired, &app_dir);
            }
            restore_installed(&installation_key).await;
            return Err(Failure::Known(format!("withdraw_export:{error}")));
        }
    }

    if app_dir.exists() || exports.iter().any(|path| path.exists()) {
        if retired.exists() {
            let _ = rename_no_replace(&retired, &app_dir);
        }
        restore_installed(&installation_key).await;
        return Err(Failure::Known("absence_unproven".to_owned()));
    }

    if retired.exists() {
        fs::remove_dir_all(&retired).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Unknown(format!("database:{error}")))?;
    Ok(())
}

async fn apply_check(paths: &DesktopPaths, applications: &Path, plan: &CheckPlan) -> Result<Observation, Failure> {
    let installation_key = plan.installation_key.clone();
    let _lock =
        crate::services::library::app_lock(paths, &installation_key, true, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
            other => Failure::Known(format!("lock_failed:{other}")),
        })?;
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let observation = inspect_copy(paths, applications, &installation_key, &installation);
    match observation {
        CopyState::Exact => {
            db::query!(
                "UPDATE installations SET state = 'installed',
                 revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
                 problem_code = NULL, last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(Observation::Exact)
        }
        CopyState::MissingExport(exports) => {
            let receipt =
                parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
            let launcher = fs::read(paths.app_dir(&installation_key).join("launch.desktop"))
                .map_err(|_| Failure::Known("missing_launcher".to_owned()))?;
            for name in exports {
                let expected = receipt
                    .exports
                    .iter()
                    .find(|export| export.name == name)
                    .ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
                if sha256_hex(&launcher) != expected.digest {
                    return Err(Failure::Known("changed_launcher".to_owned()));
                }
                publish_export(applications, &name, &launcher).await?;
            }
            db::query!(
                "UPDATE installations SET state = 'installed', problem_code = NULL,
                 revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
                 last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(Observation::Exact)
        }
        CopyState::Absent(code) | CopyState::Drift(code) | CopyState::Unavailable(code) => {
            db::query!(
                "UPDATE installations SET state = 'needs_repair', problem_code = {code}, revision = revision + 1,
                 last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(match observation {
                CopyState::Absent(_) => Observation::Absent,
                CopyState::Unavailable(_) => Observation::Unknown,
                _ => Observation::Different,
            })
        }
    }
}

fn verify_owned_tree(app_dir: &Path, receipt: &Receipt, allow_payload: bool) -> Result<(), &'static str> {
    let inventory_bytes = fs::read(app_dir.join("inventory.json")).map_err(|_| "missing_inventory")?;
    if Some(sha256_hex(&inventory_bytes).as_str()) != receipt.inventory_digest.as_deref() {
        return Err("inventory_changed");
    }
    let inventory =
        crate::services::packages::archive::Inventory::parse(&inventory_bytes).map_err(|_| "invalid_inventory")?;
    let expected: std::collections::BTreeSet<&str> = inventory.paths.iter().map(|entry| entry.path.as_str()).collect();
    let entries = fs::read_dir(app_dir).map_err(|_| "missing_entry")?;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| "missing_entry")?;
        if metadata.file_type().is_symlink() {
            return Err("extra_files");
        }
        if name == std::ffi::OsStr::new("payload") {
            if !metadata.is_dir() {
                return Err("extra_files");
            }
            if !allow_payload {
                if fs::read_dir(entry.path())
                    .map_err(|_| "missing_entry")?
                    .next()
                    .is_some()
                {
                    return Err("extra_files");
                }
                continue;
            }
            walk_payload(&entry.path(), "", &expected)?;
            continue;
        }
        if matches!(
            name.to_str(),
            Some("manifest.json" | "launch.desktop" | "inventory.json" | "icon.png")
        ) && metadata.is_file()
        {
            continue;
        }
        return Err("extra_files");
    }
    Ok(())
}

fn walk_payload(root: &Path, prefix: &str, expected: &std::collections::BTreeSet<&str>) -> Result<(), &'static str> {
    let entries = fs::read_dir(root).map_err(|_| "missing_entry")?;
    for entry in entries.filter_map(Result::ok) {
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| "missing_entry")?;
        if metadata.file_type().is_symlink() {
            return Err("extra_files");
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if !expected.contains(path.as_str()) {
            return Err("extra_files");
        }
        if metadata.is_dir() {
            walk_payload(&entry.path(), &path, expected)?;
        }
    }
    Ok(())
}

async fn complete_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    if plan.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return complete_native_remove(paths, plan).await;
    }
    #[cfg(feature = "flatpak")]
    if plan.provider == FLATPAK_PROVIDER {
        return complete_flatpak_remove(paths, plan).await;
    }
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("not_removing".to_owned()));
    }
    let app_dir = paths.app_dir(&installation_key);
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let exports = export_paths(applications, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;
    if app_dir.exists() || exports.iter().any(|path| path.exists()) {
        return Err(Failure::Known("absence_unproven".to_owned()));
    }
    let retired = paths.retired.join(&plan.operation_key);
    if retired.exists() {
        verify_owned_tree(&retired, &receipt, true).map_err(|code| Failure::Known(code.to_owned()))?;
        fs::remove_dir_all(&retired).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    }
    db::query!(
        "UPDATE installations SET state = 'removed', revision = revision + 1, removed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn restore_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    let installation_key = plan.installation_key.clone();
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("restore_unsafe".to_owned()));
    }
    #[cfg(feature = "flatpak")]
    if plan.provider == FLATPAK_PROVIDER {
        if matches!(inspect_flatpak(&installation), FlatpakState::Exact) {
            restore_installed(&installation_key).await;
            return Ok(());
        }
        return Err(Failure::Known("restore_unsafe".to_owned()));
    }
    verify_installed_copy(
        paths,
        applications,
        &installation_key,
        "installed",
        installation.receipt_json.as_deref(),
        installation.receipt_digest.as_deref(),
    )
    .map_err(|code| Failure::Known(code.to_owned()))?;
    db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = 'interrupted_removal',
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn restore_installed(installation_key: &str) {
    let _ = db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await;
}

async fn close_reservation(installation_key: &str) {
    let _ = db::query!(
        "UPDATE installations SET state = 'removed', removed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await;
}

async fn observe_install_key(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    operation_key: &str,
) -> Observation {
    let Ok(Some(installation)) = load_installation(installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    if !paths.app_dir(installation_key).exists() {
        return Observation::Absent;
    }
    if installation.state == "pending" {
        return verify_published(paths, applications, installation_key, operation_key)
            .map_or(Observation::Different, |()| Observation::Exact);
    }
    verify_installed_files(paths, applications, installation_key, &installation)
        .await
        .map_or(Observation::Different, |()| Observation::Exact)
}

/// Verify a freshly published entry before the SQL row is finished.
fn verify_published(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    operation_key: &str,
) -> Result<(), &'static str> {
    let app_dir = paths.app_dir(installation_key);
    let (_, receipt) = read_receipt_in(&app_dir).map_err(|_| "missing_receipt")?;
    if receipt.installation_key != installation_key || receipt.operation_key != operation_key {
        return Err("receipt_mismatch");
    }
    let entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return Err("invalid_locator"),
    };
    if !entry.starts_with("payload/") || !safe_relative(entry) {
        return Err("invalid_locator");
    }
    verify_inventory(&app_dir, &receipt)?;
    require_executable(&app_dir.join(entry)).map_err(|_| "not_executable")?;
    if !export_paths(applications, &receipt)
        .is_ok_and(|paths| !paths.is_empty() && paths.iter().all(|path| path.is_file()))
    {
        return Err("missing_export");
    }
    Ok(())
}

async fn observe_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    let receipt = parse_stored_receipt(&installation);
    let exports_present = receipt
        .as_ref()
        .and_then(|receipt| export_paths(applications, receipt).ok())
        .is_some_and(|paths| paths.iter().any(|path| path.exists()));
    match installation.state.as_str() {
        "removed" | "removing" if !app_dir.exists() && !exports_present => Observation::Absent,
        "installed" | "pending" if app_dir.exists() => Observation::Exact,
        _ => Observation::Different,
    }
}

enum CopyState {
    Exact,
    MissingExport(Vec<String>),
    Absent(&'static str),
    Drift(&'static str),
    Unavailable(&'static str),
}

fn inspect_copy(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    installation: &Installation,
) -> CopyState {
    if !matches!(installation.provider.as_str(), PROVIDER | TAR_PROVIDER) {
        return CopyState::Unavailable("provider_unavailable");
    }
    if installation.state == "removed" {
        return CopyState::Absent("already_removed");
    }
    if parse_stored_receipt(installation).is_none() {
        return CopyState::Drift("invalid_receipt");
    }
    let Some(expected) = installation.receipt_digest.as_deref() else {
        return CopyState::Drift("invalid_receipt");
    };
    let app_dir = paths.app_dir(installation_key);
    if !app_dir.is_dir() {
        return CopyState::Absent("missing_entry");
    }
    let Ok((bytes, disk_receipt)) = read_receipt_in(&app_dir) else {
        return CopyState::Drift("missing_receipt");
    };
    if sha256_hex(&bytes) != expected || disk_receipt.installation_key != installation_key {
        return CopyState::Drift("receipt_changed");
    }
    let entry = match &disk_receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return CopyState::Drift("invalid_locator"),
    };
    if !entry.starts_with("payload/") || !safe_relative(entry) {
        return CopyState::Drift("invalid_locator");
    }
    let payload = app_dir.join(entry);
    if !payload.is_file() {
        return CopyState::Absent("missing_entry");
    }
    if let Err(code) = verify_inventory(&app_dir, &disk_receipt) {
        return CopyState::Drift(code);
    }
    if require_executable(&payload).is_err() {
        return CopyState::Drift("not_executable");
    }

    let mut missing = Vec::new();
    for export in &disk_receipt.exports {
        let path = applications.join(&export.name);
        if !path.exists() {
            missing.push(export.name.clone());
            continue;
        }
        match crate::services::library::sha256_file(&path) {
            Ok(digest) if digest == export.digest => {}
            _ => return CopyState::Drift("changed_export"),
        }
    }
    if !missing.is_empty() {
        let Some(launcher) = fs::read(app_dir.join("launch.desktop")).ok() else {
            return CopyState::Drift("missing_launcher");
        };
        let launcher_digest = sha256_hex(&launcher);
        if disk_receipt
            .exports
            .iter()
            .any(|export| missing.contains(&export.name) && export.digest != launcher_digest)
        {
            return CopyState::Drift("changed_launcher");
        }
        return CopyState::MissingExport(missing);
    }
    CopyState::Exact
}

/// Verify a launchable or removable copy using the receipt and the immutable artifact pin.
pub async fn verify_installed_files(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    installation: &Installation,
) -> Result<(), &'static str> {
    verify_installed_copy(
        paths,
        applications,
        installation_key,
        &installation.state,
        installation.receipt_json.as_deref(),
        installation.receipt_digest.as_deref(),
    )
    .map(|_| ())
}

/// Verify one managed copy from its SQL receipt projection and the files on disk.
pub fn verify_installed_copy(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    state: &str,
    receipt_json: Option<&str>,
    receipt_digest_value: Option<&str>,
) -> Result<Receipt, &'static str> {
    if state != "installed" {
        return Err("not_installed");
    }
    let stored = receipt_json.ok_or("invalid_receipt")?;
    let receipt: Receipt = serde_json::from_str(stored).map_err(|_| "invalid_receipt")?;
    receipt.validate().map_err(|_| "invalid_receipt")?;
    if receipt.installation_key != installation_key {
        return Err("receipt_mismatch");
    }
    let expected = receipt_digest_value.ok_or("invalid_receipt")?;
    if receipt_digest(&receipt).map_err(|_| "invalid_receipt")? != expected {
        return Err("receipt_changed");
    }
    let app_dir = paths.app_dir(installation_key);
    let (bytes, disk_receipt) = read_receipt_in(&app_dir).map_err(|_| "missing_receipt")?;
    if sha256_hex(&bytes) != expected || disk_receipt.installation_key != installation_key {
        return Err("receipt_changed");
    }
    let entry = match &disk_receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return Err("invalid_locator"),
    };
    if !entry.starts_with("payload/") || !safe_relative(entry) {
        return Err("invalid_locator");
    }
    verify_inventory(&app_dir, &disk_receipt)?;
    let payload = app_dir.join(entry);
    if !payload.is_file() {
        return Err("missing_payload");
    }
    require_executable(&payload).map_err(|_| "not_executable")?;
    if !export_paths(applications, &receipt)
        .is_ok_and(|paths| !paths.is_empty() && paths.iter().all(|path| path.is_file()))
    {
        return Err("missing_export");
    }
    Ok(disk_receipt)
}

fn verify_inventory(app_dir: &Path, receipt: &Receipt) -> Result<(), &'static str> {
    let expected = receipt.inventory_digest.as_deref().ok_or("invalid_inventory")?;
    let bytes = fs::read(app_dir.join("inventory.json")).map_err(|_| "missing_inventory")?;
    if sha256_hex(&bytes) != expected {
        return Err("inventory_changed");
    }
    let inventory = crate::services::packages::archive::Inventory::parse(&bytes).map_err(|_| "invalid_inventory")?;
    let locator_entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => {
            entry.strip_prefix("payload/").unwrap_or(entry.as_str())
        }
        _ => return Err("invalid_locator"),
    };
    let mut expected_paths = std::collections::BTreeSet::new();
    for entry in &inventory.paths {
        let relative = entry.path.strip_prefix("payload/").unwrap_or(&entry.path);
        if !safe_relative(relative) {
            return Err("invalid_inventory");
        }
        expected_paths.insert(relative.to_owned());
        let path = app_dir.join("payload").join(relative);
        let metadata = fs::symlink_metadata(&path).map_err(|_| "missing_payload")?;
        if metadata.file_type().is_symlink() {
            return Err("inventory_changed");
        }
        match entry.kind {
            crate::services::packages::archive::EntryKind::Dir => {
                if !metadata.is_dir() {
                    return Err("inventory_changed");
                }
            }
            crate::services::packages::archive::EntryKind::File => {
                if !metadata.is_file() {
                    return Err("inventory_changed");
                }
                if metadata.len() != entry.bytes {
                    return Err(if entry.path == locator_entry {
                        "changed_payload"
                    } else {
                        "inventory_changed"
                    });
                }
                let digest = crate::services::library::sha256_file(&path).map_err(|_| "missing_payload")?;
                if Some(digest.as_str()) != entry.sha256.as_deref() {
                    return Err(if relative == locator_entry {
                        "changed_payload"
                    } else {
                        "inventory_changed"
                    });
                }
            }
        }
        if metadata.permissions().mode() & 0o777 != entry.mode {
            return Err("inventory_changed");
        }
    }

    let payload = app_dir.join("payload");
    let mut actual = std::collections::BTreeSet::new();
    collect_payload(&payload, "", &mut actual)?;
    if actual != expected_paths {
        return Err("inventory_changed");
    }
    Ok(())
}

fn collect_payload(
    root: &Path,
    prefix: &str,
    found: &mut std::collections::BTreeSet<String>,
) -> Result<(), &'static str> {
    let entries = fs::read_dir(root).map_err(|_| "missing_payload")?;
    for entry in entries.filter_map(Result::ok) {
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| "missing_payload")?;
        if metadata.file_type().is_symlink() {
            return Err("inventory_changed");
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        found.insert(path.clone());
        if metadata.is_dir() {
            collect_payload(&entry.path(), &path, found)?;
        }
    }
    Ok(())
}

fn safe_relative(value: &str) -> bool {
    if value.is_empty() || value.starts_with('/') || value.contains('\\') || value.chars().any(char::is_control) {
        return false;
    }
    value
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn parse_stored_receipt(installation: &Installation) -> Option<Receipt> {
    let stored = installation.receipt_json.as_deref()?;
    let receipt: Receipt = serde_json::from_str(stored).ok()?;
    receipt.validate().ok()?;
    Some(receipt)
}

fn export_paths(applications: &Path, receipt: &Receipt) -> Result<Vec<PathBuf>, &'static str> {
    let mut paths = Vec::new();
    for export in &receipt.exports {
        if export.kind != "desktop" || export.name.contains('/') || export.name.contains('\\') {
            return Err("invalid_export");
        }
        let path = applications.join(&export.name);
        if path.exists() {
            let digest = crate::services::library::sha256_file(&path).map_err(|_| "invalid_export")?;
            if digest != export.digest {
                return Err("changed_export");
            }
        }
        paths.push(path);
    }
    Ok(paths)
}

async fn load_installation(installation_key: &str) -> Result<Option<Installation>, laravel::Error> {
    Installation::query()
        .filter(Installation::public_key.eq(installation_key))
        .first()
        .await
}

pub fn applications_dir() -> Result<PathBuf, std::io::Error> {
    crate::services::library::desktop_data_home()
        .map(|home| home.join("applications"))
        .map_err(std::io::Error::other)
}

pub fn paths_for(data_dir: impl Into<PathBuf>) -> DesktopPaths {
    DesktopPaths::from_data_dir(data_dir)
}

fn verify_staged_file(path: &Path) -> Result<(), PlanFailure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| PlanFailure::new("missing_input", "the staged file is no longer available"))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(PlanFailure::new(
            "invalid_input",
            "the staged input is not a regular file",
        ));
    }
    Ok(())
}

fn tar_family_refusal(path: &Path, source_name: &str) -> Option<PlanFailure> {
    use crate::services::intake::{Family, refine_tar};
    match refine_tar(Family::Tar, path, source_name) {
        Family::Tar => None,
        Family::Xbps => Some(PlanFailure::new(
            "package_archive",
            "this is a Void Linux (XBPS) package, not a portable application",
        )),
        Family::Slackware => Some(PlanFailure::new(
            "package_archive",
            "this is a Slackware package, not a portable application",
        )),
        Family::Pacman => Some(PlanFailure::new(
            "package_archive",
            "this is an Arch package, not a portable application",
        )),
        Family::Aur => Some(PlanFailure::new(
            "package_archive",
            "this is an AUR source archive, not a portable application",
        )),
        Family::Apk => Some(PlanFailure::new(
            "package_archive",
            "this is an Alpine package, not a portable application",
        )),
        Family::FormatMismatch => Some(PlanFailure::new(
            "format_mismatch",
            "the archive compression does not match its name",
        )),
        Family::Ambiguous => Some(PlanFailure::new(
            "ambiguous_archive",
            "the archive has conflicting or incomplete package metadata",
        )),
        Family::Unreadable => Some(PlanFailure::new(
            "unreadable",
            "the archive could not be scanned safely",
        )),
        _ => Some(PlanFailure::new("unsupported_format", "this archive is not portable")),
    }
}

fn image_failure(error: AppImageError) -> PlanFailure {
    PlanFailure::new(error.code, error.message)
}

fn image_apply_failure(error: AppImageError) -> Failure {
    match error.code {
        "wrong_architecture" => Failure::Known("wrong_architecture".to_owned()),
        "unreadable" | "not_a_file" => Failure::Known("missing_input".to_owned()),
        _ => Failure::Known("invalid_layout".to_owned()),
    }
}

fn database_failure(error: laravel::Error) -> PlanFailure {
    PlanFailure::new("database", error.to_string())
}

fn io_failure(error: std::io::Error) -> Failure {
    Failure::Known(format!("storage:{error}"))
}

fn ownership_key(native_id: &str, arch: &str) -> String {
    sha256_hex(format!("{PROVIDER}\0{PROFILE}\0{native_id}\0{arch}\0local"))
}

fn app_key(native_id: &str, arch: &str) -> String {
    sha256_hex(format!("app\0{PROVIDER}\0{native_id}\0{arch}"))
}

fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        "arm" => "armhf",
        other => other,
    }
}

fn fallback_name(source_name: &str) -> String {
    const SUFFIXES: [&str; 10] = [
        ".appimage",
        ".tar.gz",
        ".tgz",
        ".tar.xz",
        ".txz",
        ".tar.zst",
        ".tar.bz2",
        ".tbz2",
        ".tar",
        "",
    ];
    let lower = source_name.to_ascii_lowercase();
    let mut stem = source_name;
    for suffix in SUFFIXES {
        if !suffix.is_empty() && lower.ends_with(suffix) && source_name.len() >= suffix.len() {
            stem = &source_name[..source_name.len() - suffix.len()];
            break;
        }
    }
    let cleaned: String = stem
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "AppImage application".to_owned()
    } else {
        cleaned
    }
}

fn copy_and_hash(source: &Path, target: &Path) -> Result<String, Failure> {
    let mut input = File::open(source).map_err(|error| Failure::Known(format!("missing_input:{error}")))?;
    let mut hasher = Sha256::new();
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)
        .map_err(io_failure)?;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(io_failure)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read]).map_err(io_failure)?;
    }
    output.sync_all().map_err(io_failure)?;
    Ok(hex(&hasher.finalize()))
}

fn write_private(path: &Path, bytes: &[u8], mode: u32) -> Result<(), Failure> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .map_err(io_failure)?;
    file.write_all(bytes).map_err(io_failure)?;
    file.sync_all().map_err(io_failure)?;
    Ok(())
}

fn inventory_json(payload_digest: &str, bytes: u64) -> String {
    let inventory = serde_json::json!({
        "version": 1,
        "paths": [{
            "path": "app.AppImage",
            "kind": "file",
            "mode": 0o500,
            "bytes": bytes,
            "sha256": payload_digest,
        }]
    });
    serde_json::to_string(&inventory).expect("inventory serializes")
}

fn desktop_entry(
    name: &str,
    manager: &Path,
    installation_key: &str,
    icon: &str,
    mime_types: Option<&str>,
) -> Result<String, Failure> {
    if require_key(installation_key).is_err() {
        return Err(Failure::Known("invalid_key".to_owned()));
    }
    let manager = manager.to_string_lossy();
    let mime_line = mime_types
        .map(|value| format!("MimeType={}\n", escape_string(value)))
        .unwrap_or_default();
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment=Managed by AIO PAC Manager\nExec={} --launch {} %U\nIcon={}\nTerminal=false\nCategories=Utility;\nStartupNotify=true\n{}",
        escape_string(name),
        quote_exec(&manager),
        installation_key,
        escape_string(icon),
        mime_line
    ))
}

fn escape_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            character if character.is_control() => {}
            character => escaped.push(character),
        }
    }
    escaped
}

fn quote_exec(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' | '"' | '`' | '$' => {
                quoted.push('\\');
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

fn export_name(installation_key: &str) -> String {
    format!("com.kp.aiopacmanager.i{installation_key}.desktop")
}

fn manager_executable() -> PathBuf {
    std::env::var_os("AIO_MANAGER_EXECUTABLE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_exe().unwrap_or_else(|_| PathBuf::from("aio-pac-manager")))
}

fn sync_dir(path: &Path) -> std::io::Result<()> {
    File::open(path)?.sync_all()
}

fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

fn require_executable(path: &Path) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(path).map_err(io_failure)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(Failure::Known("missing_payload".to_owned()));
    }
    if metadata.permissions().mode() & 0o100 == 0 {
        return Err(Failure::Known("not_executable".to_owned()));
    }
    Ok(())
}

fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
}

fn require_key(value: &str) -> Result<(), ()> {
    if value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(())
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}
