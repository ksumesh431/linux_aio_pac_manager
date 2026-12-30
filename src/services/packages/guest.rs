//! Rootless Podman guest profile and OCI image operations.
//!
//! S11 deliberately exposes no arbitrary image-running page: this module is a
//! typed substrate used by the lab harness and later family adapters.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;
use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

pub const PROVIDER: &str = "guest";
pub const PROFILE: &str = "ubuntu-24.04-gui-test";
pub const GUEST_UID: u32 = 1000;
pub const GUEST_HOME: &str = "/home/ubuntu";
const PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/ubuntu-24.04-gui-test.json");
const DEBIAN_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/debian-trixie-apt-test.json");
const UBUNTU_APT_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/ubuntu-noble-apt-test.json");
const FEDORA_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/fedora-43-rpm-test.json");
const ARCH_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/arch-rolling-pacman-test.json");
const ALPINE_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/alpine-322-apk-test.json");
const VOID_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/void-rolling-xbps-test.json");
const SLACKWARE_PROFILE_JSON: &str = include_str!("../../../resources/guest-profiles/slackware-150-pkgtools-test.json");
pub const PROFILE_DEBIAN: &str = "debian-trixie-apt-test";
pub const PROFILE_UBUNTU_APT: &str = "ubuntu-noble-apt-test";
pub const PROFILE_FEDORA: &str = "fedora-43-rpm-test";
pub const PROFILE_ARCH: &str = "arch-rolling-pacman-test";
pub const PROFILE_ALPINE: &str = "alpine-322-apk-test";
pub const PROFILE_VOID: &str = "void-rolling-xbps-test";
pub const PROFILE_SLACKWARE: &str = "slackware-150-pkgtools-test";
const LABEL_PREFIX: &str = "io.aiopac";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuestProfile {
    pub schema: u32,
    pub id: String,
    pub release: String,
    #[serde(default)]
    pub apt_suite: Option<String>,
    pub host_arch: String,
    pub guest_arch: String,
    pub family: String,
    pub manager_version_range: String,
    #[serde(default)]
    pub native_manager_version: Option<String>,
    #[serde(default)]
    pub native_package_snapshot: Option<String>,
    pub base_reference: String,
    pub base_sha256: String,
    pub publisher_policy_id: String,
    pub base_download_bytes: u64,
    pub expected_os_id: String,
    pub supported_repo_kinds: Vec<String>,
    pub default_sources: Vec<String>,
    pub native_key_ids: Vec<String>,
    #[serde(default)]
    pub native_key_fingerprints: Vec<String>,
    pub resolver_protocol_version: u32,
    pub gui_features: Vec<String>,
    pub test_image_reference: String,
    pub verified_test_image_digest: String,
}

static UBUNTU_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(PROFILE_JSON).expect("the pinned guest profile is valid JSON"));
static DEBIAN_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(DEBIAN_PROFILE_JSON).expect("the pinned Debian guest profile is valid JSON"));
static UBUNTU_APT_PROFILE: LazyLock<GuestProfile> = LazyLock::new(|| {
    serde_json::from_str(UBUNTU_APT_PROFILE_JSON).expect("the pinned Ubuntu guest profile is valid JSON")
});
static FEDORA_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(FEDORA_PROFILE_JSON).expect("the pinned Fedora guest profile is valid JSON"));
static ARCH_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(ARCH_PROFILE_JSON).expect("the pinned Arch guest profile is valid JSON"));
static ALPINE_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(ALPINE_PROFILE_JSON).expect("the pinned Alpine guest profile is valid JSON"));
static VOID_PROFILE: LazyLock<GuestProfile> =
    LazyLock::new(|| serde_json::from_str(VOID_PROFILE_JSON).expect("the pinned Void guest profile is valid JSON"));
static SLACKWARE_PROFILE: LazyLock<GuestProfile> = LazyLock::new(|| {
    serde_json::from_str(SLACKWARE_PROFILE_JSON).expect("the pinned Slackware guest profile is valid JSON")
});

pub fn profile() -> &'static GuestProfile {
    &UBUNTU_PROFILE
}

pub fn debian_profile() -> &'static GuestProfile {
    &DEBIAN_PROFILE
}

#[must_use]
pub fn fedora_profile() -> &'static GuestProfile {
    &FEDORA_PROFILE
}

#[must_use]
pub fn arch_profile() -> &'static GuestProfile {
    &ARCH_PROFILE
}

#[must_use]
pub fn alpine_profile() -> &'static GuestProfile {
    &ALPINE_PROFILE
}

#[must_use]
pub fn void_profile() -> &'static GuestProfile {
    &VOID_PROFILE
}

#[must_use]
pub fn slackware_profile() -> &'static GuestProfile {
    &SLACKWARE_PROFILE
}

/// The two profiles that publish an APT package database, in stable order.
#[must_use]
pub fn apt_profiles() -> [&'static GuestProfile; 2] {
    [&DEBIAN_PROFILE, &UBUNTU_APT_PROFILE]
}

/// Resolve one APT family token to its pinned profile.
#[must_use]
pub fn apt_profile(family: &str) -> Option<&'static GuestProfile> {
    apt_profiles().into_iter().find(|profile| profile.family == family)
}

#[must_use]
pub fn profile_by_id(id: &str) -> Option<&'static GuestProfile> {
    [
        &*UBUNTU_PROFILE,
        &*DEBIAN_PROFILE,
        &*UBUNTU_APT_PROFILE,
        &*FEDORA_PROFILE,
        &*ARCH_PROFILE,
        &*ALPINE_PROFILE,
        &*VOID_PROFILE,
        &*SLACKWARE_PROFILE,
    ]
    .into_iter()
    .find(|profile| profile.id == id)
}

#[must_use]
pub fn profile_by_digest(digest: &str) -> Option<&'static GuestProfile> {
    [
        &*UBUNTU_PROFILE,
        &*DEBIAN_PROFILE,
        &*UBUNTU_APT_PROFILE,
        &*FEDORA_PROFILE,
        &*ARCH_PROFILE,
        &*ALPINE_PROFILE,
        &*VOID_PROFILE,
        &*SLACKWARE_PROFILE,
    ]
    .into_iter()
    .find(|profile| profile_digest_for(profile) == digest)
}

#[must_use]
pub fn profile_manifest(profile: &GuestProfile) -> &'static str {
    if profile.id == DEBIAN_PROFILE.id {
        DEBIAN_PROFILE_JSON
    } else if profile.id == UBUNTU_APT_PROFILE.id {
        UBUNTU_APT_PROFILE_JSON
    } else if profile.id == FEDORA_PROFILE.id {
        FEDORA_PROFILE_JSON
    } else if profile.id == ARCH_PROFILE.id {
        ARCH_PROFILE_JSON
    } else if profile.id == ALPINE_PROFILE.id {
        ALPINE_PROFILE_JSON
    } else if profile.id == VOID_PROFILE.id {
        VOID_PROFILE_JSON
    } else if profile.id == SLACKWARE_PROFILE.id {
        SLACKWARE_PROFILE_JSON
    } else {
        PROFILE_JSON
    }
}

#[must_use]
pub fn profile_digest_for(profile: &GuestProfile) -> String {
    sha256_hex(profile_manifest(profile).as_bytes())
}

#[must_use]
pub fn profile_digest() -> String {
    sha256_hex(PROFILE_JSON.as_bytes())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuestRuntimeInfo {
    pub id: String,
    pub family: String,
    pub release: String,
    pub manager_version_range: String,
    pub native_manager_version: Option<String>,
    pub base_download_bytes: u64,
    pub optional_tool: &'static str,
}

/// Embedded optional guest profiles for the Repositories capability display.
#[must_use]
pub fn runtime_info() -> Vec<GuestRuntimeInfo> {
    [
        &*DEBIAN_PROFILE,
        &*UBUNTU_APT_PROFILE,
        &*FEDORA_PROFILE,
        &*ARCH_PROFILE,
        &*ALPINE_PROFILE,
        &*VOID_PROFILE,
        &*SLACKWARE_PROFILE,
        &*UBUNTU_PROFILE,
    ]
    .into_iter()
    .map(|profile| GuestRuntimeInfo {
        id: profile.id.clone(),
        family: profile.family.clone(),
        release: profile.release.clone(),
        manager_version_range: profile.manager_version_range.clone(),
        native_manager_version: profile.native_manager_version.clone(),
        base_download_bytes: profile.base_download_bytes,
        optional_tool: "Podman",
    })
    .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestError {
    pub code: &'static str,
    pub message: String,
}

impl GuestError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuestCapability {
    pub available: bool,
    pub reason_code: Option<&'static str>,
    pub engine_version: Option<String>,
    pub rootless: bool,
    pub storage_driver: Option<String>,
    pub arch: Option<String>,
    pub base_present: bool,
    pub test_image_present: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuestImage {
    pub id: String,
    pub reference: String,
    pub size: u64,
    pub labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuestInstance {
    pub container_id: String,
    pub name: String,
    pub image_id: String,
}

pub fn label_key(name: &str) -> String {
    format!("{LABEL_PREFIX}.{name}")
}

pub fn labels(operation_key: &str, installation_key: &str, role: &str) -> Vec<(String, String)> {
    labels_for(profile(), operation_key, installation_key, role)
}

pub fn labels_for(
    profile: &GuestProfile,
    operation_key: &str,
    installation_key: &str,
    role: &str,
) -> Vec<(String, String)> {
    vec![
        (label_key("manager"), "aio-pac-manager".to_owned()),
        (label_key("profile"), profile.id.clone()),
        (label_key("profileDigest"), profile_digest_for(profile)),
        (label_key("operation"), operation_key.to_owned()),
        (label_key("installation"), installation_key.to_owned()),
        (label_key("role"), role.to_owned()),
    ]
}

/// The labels that prove who owns an image. They stay valid when a profile changes.
pub fn owner_labels(operation_key: &str, installation_key: &str, role: &str) -> Vec<(String, String)> {
    vec![
        (label_key("manager"), "aio-pac-manager".to_owned()),
        (label_key("operation"), operation_key.to_owned()),
        (label_key("installation"), installation_key.to_owned()),
        (label_key("role"), role.to_owned()),
    ]
}

pub fn container_name(role: &str, operation_key: &str, installation_key: &str) -> Result<String, GuestError> {
    if !matches!(role, "installer" | "launch" | "builder" | "app") {
        return Err(GuestError::new("invalid_label", "the guest role is not supported"));
    }
    if operation_key.len() != 32
        || !operation_key.chars().all(|ch| ch.is_ascii_hexdigit())
        || installation_key.len() != 32
        || !installation_key.chars().all(|ch| ch.is_ascii_hexdigit())
    {
        return Err(GuestError::new(
            "invalid_label",
            "the operation or installation key is invalid",
        ));
    }
    Ok(format!("aio-{role}-{}-{}", &installation_key[..8], &operation_key[..8]))
}

pub fn image_tag(installation_key: &str, generation: u32) -> Result<String, GuestError> {
    if installation_key.len() != 32 || !installation_key.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(GuestError::new("invalid_label", "the installation key is invalid"));
    }
    Ok(format!("localhost/aio-guest-{installation_key}:g{generation}"))
}

async fn podman(
    action: RunnerAction,
    args: impl IntoIterator<Item = String>,
) -> Result<runner::RunnerOutput, GuestError> {
    podman_with_timeout(action, args, Duration::from_secs(60)).await
}

async fn podman_with_timeout(
    action: RunnerAction,
    args: impl IntoIterator<Item = String>,
    timeout: Duration,
) -> Result<runner::RunnerOutput, GuestError> {
    let mut spec = CommandSpec::new(action, Program::Podman).args(args);
    spec.timeout = timeout;
    spec = spec
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default());
    if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
        spec = spec.env("XDG_RUNTIME_DIR", value);
    }
    runner::run(&spec).await.map_err(|error| match error {
        runner::RunnerError::Timeout => GuestError::new("provider_timeout", "the container engine timed out"),
        runner::RunnerError::Spawn(_) => GuestError::new("provider_unavailable", "the container engine is unavailable"),
        runner::RunnerError::NoStatus => GuestError::new("provider_failed", "the container engine returned no status"),
    })
}

fn checked(output: runner::RunnerOutput, code: &'static str) -> Result<String, GuestError> {
    if output.code == Some(0) {
        Ok(output.stdout)
    } else {
        let message = output.stderr.lines().last().unwrap_or("the container engine failed");
        Err(GuestError::new(code, message))
    }
}

pub async fn capability() -> GuestCapability {
    let version = podman(
        RunnerAction::Capability,
        [
            "version".to_owned(),
            "--format".to_owned(),
            "{{.Client.Version}}".to_owned(),
        ],
    )
    .await;
    let info = podman(
        RunnerAction::Capability,
        ["info".to_owned(), "--format".to_owned(), "json".to_owned()],
    )
    .await;
    let base_present = image_exists(&profile().base_reference).await;
    let test_image_present = image_exists(&profile().test_image_reference).await;
    let (Ok(version), Ok(info)) = (version, info) else {
        return GuestCapability {
            available: false,
            reason_code: Some("provider_unavailable"),
            engine_version: None,
            rootless: false,
            storage_driver: None,
            arch: None,
            base_present,
            test_image_present,
        };
    };
    if version.code != Some(0) || info.code != Some(0) {
        return GuestCapability {
            available: false,
            reason_code: Some("provider_unavailable"),
            engine_version: None,
            rootless: false,
            storage_driver: None,
            arch: None,
            base_present,
            test_image_present,
        };
    }
    let gui = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    let mut capability = capability_from(version.stdout.trim(), &info.stdout, gui);
    capability.base_present = base_present;
    capability.test_image_present = test_image_present;
    capability
}

fn capability_from(version: &str, info: &str, gui: bool) -> GuestCapability {
    let info: serde_json::Value = serde_json::from_str(info).unwrap_or_default();
    let rootless = info.pointer("/host/security/rootless").and_then(|v| v.as_bool()) == Some(true);
    let storage_driver = info
        .pointer("/store/graphDriverName")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let arch = info.pointer("/host/arch").and_then(|v| v.as_str()).map(str::to_owned);
    let available = rootless
        && matches!(storage_driver.as_deref(), Some("overlay" | "fuse-overlayfs"))
        && arch.as_deref() == Some("amd64")
        && gui;
    let reason_code = if !rootless {
        Some("rootless_required")
    } else if !matches!(storage_driver.as_deref(), Some("overlay" | "fuse-overlayfs")) {
        Some("unsupported_storage")
    } else if arch.as_deref() != Some("amd64") {
        Some("wrong_arch")
    } else if !gui {
        Some("gui_unavailable")
    } else {
        None
    };
    GuestCapability {
        available,
        reason_code,
        engine_version: Some(version.to_owned()),
        rootless,
        storage_driver,
        arch,
        base_present: false,
        test_image_present: false,
    }
}

pub async fn image_exists(reference: &str) -> bool {
    podman(
        RunnerAction::Inspect,
        ["image".to_owned(), "exists".to_owned(), reference.to_owned()],
    )
    .await
    .map(|output| output.code == Some(0))
    .unwrap_or(false)
}

/// Like `image_exists`, but a Podman failure is an error and not "missing".
pub async fn image_present(reference: &str) -> Result<bool, GuestError> {
    let output = podman(
        RunnerAction::Inspect,
        ["image".to_owned(), "exists".to_owned(), reference.to_owned()],
    )
    .await?;
    match output.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(GuestError::new(
            "provider_unavailable",
            "Podman could not read the guest images",
        )),
    }
}

pub async fn inspect_image(reference: &str) -> Result<GuestImage, GuestError> {
    let output = podman(
        RunnerAction::Inspect,
        [
            "image".to_owned(),
            "inspect".to_owned(),
            "--format".to_owned(),
            "{{json .}}".to_owned(),
            reference.to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "image_missing")?;
    let value: serde_json::Value = serde_json::from_str(&output)
        .map_err(|_| GuestError::new("invalid_engine_output", "the image JSON is invalid"))?;
    let id = value
        .get("Id")
        .and_then(|v| v.as_str())
        .and_then(normalize_image_id)
        .ok_or_else(|| GuestError::new("invalid_engine_output", "the image id is missing"))?;
    if !valid_image_id(&id) {
        return Err(GuestError::new(
            "invalid_engine_output",
            "the image id is not a sha256 digest",
        ));
    }
    let labels: std::collections::BTreeMap<String, String> = value
        .get("Labels")
        .and_then(|v| v.as_object())
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    Ok(GuestImage {
        id,
        reference: reference.to_owned(),
        size: value.get("Size").and_then(|v| v.as_u64()).unwrap_or(0),
        labels,
        parent: value.get("Parent").and_then(|v| v.as_str()).map(str::to_owned),
    })
}

fn normalize_image_id(value: &str) -> Option<String> {
    if valid_image_id(value) {
        return Some(value.to_owned());
    }
    if value.len() == 64 && value.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Some(format!("sha256:{value}"));
    }
    None
}

pub fn valid_image_id(value: &str) -> bool {
    value.len() == 71 && value.starts_with("sha256:") && value[7..].chars().all(|ch| ch.is_ascii_hexdigit())
}

pub async fn verify_image(
    reference: &str,
    expected_id: &str,
    expected: &[(String, String)],
) -> Result<GuestImage, GuestError> {
    let image = inspect_image(reference).await?;
    if image.id != expected_id {
        return Err(GuestError::new(
            "image_identity",
            "the image id does not match the receipt",
        ));
    }
    for (key, value) in expected {
        if image.labels.get(key) != Some(value) {
            return Err(GuestError::new("image_identity", "the image labels do not match"));
        }
    }
    Ok(image)
}

pub async fn verify_image_labels(reference: &str, expected: &[(String, String)]) -> Result<GuestImage, GuestError> {
    let image = inspect_image(reference).await?;
    for (key, value) in expected {
        if image.labels.get(key) != Some(value) {
            return Err(GuestError::new("image_identity", "the image labels do not match"));
        }
    }
    Ok(image)
}

/// Return the verified test runtime when present, otherwise pull the pinned
/// base image so official-repository resolution can run without manual setup.
pub async fn ensure_runtime_image(profile: &GuestProfile) -> Result<GuestImage, GuestError> {
    if let Ok(image) = inspect_image(&profile.test_image_reference).await
        && image.id == profile.verified_test_image_digest
    {
        return Ok(image);
    }
    if !image_exists(&profile.base_reference).await {
        let output = podman_with_timeout(
            RunnerAction::Fetch,
            ["pull".to_owned(), "--quiet".to_owned(), profile.base_reference.clone()],
            Duration::from_secs(300),
        )
        .await?;
        checked(output, "base_fetch_failed")?;
    }
    inspect_image(&profile.base_reference).await
}

/// Whether a guest runtime can be used here. A missing image does not count
/// against it, because `ensure_runtime_image` downloads the pinned base.
pub async fn runtime_obtainable() -> bool {
    podman(
        RunnerAction::Capability,
        [
            "version".to_owned(),
            "--format".to_owned(),
            "{{.Client.Version}}".to_owned(),
        ],
    )
    .await
    .is_ok_and(|output| output.code == Some(0))
}

pub async fn runtime_image_matches(profile: &GuestProfile, digest: &str) -> bool {
    if digest == profile.verified_test_image_digest {
        return true;
    }
    inspect_image(&profile.base_reference)
        .await
        .map(|image| image.id == digest)
        .unwrap_or(false)
}

pub async fn prepare_base() -> Result<GuestImage, GuestError> {
    let profile = profile();
    if !image_exists(&profile.base_reference).await {
        let output = podman_with_timeout(
            RunnerAction::Fetch,
            ["pull".to_owned(), "--quiet".to_owned(), profile.base_reference.clone()],
            Duration::from_secs(300),
        )
        .await?;
        checked(output, "base_fetch_failed")?;
    }
    inspect_image(&profile.base_reference).await
}

pub async fn create_transient(
    image_id: &str,
    operation_key: &str,
    installation_key: &str,
) -> Result<String, GuestError> {
    let name = container_name("installer", operation_key, installation_key)?;
    let mut args = vec![
        "create".to_owned(),
        "--name".to_owned(),
        name.clone(),
        "--pull=never".to_owned(),
        "--network=none".to_owned(),
        "--user".to_owned(),
        format!("{GUEST_UID}:{GUEST_UID}"),
        "--workdir".to_owned(),
        GUEST_HOME.to_owned(),
    ];
    for (key, value) in labels(operation_key, installation_key, "installer") {
        args.push("--label".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.push(image_id.to_owned());
    args.push("/bin/sleep".to_owned());
    args.push("3600".to_owned());
    let output = podman(RunnerAction::Install, args).await?;
    checked(output, "installer_create_failed")?;
    Ok(name)
}

/// Run one exact command in a disposable inspection container.
pub async fn run_once(
    image_id: &str,
    args: Vec<String>,
    timeout: Duration,
) -> Result<runner::RunnerOutput, GuestError> {
    if !valid_image_id(image_id) {
        return Err(GuestError::new("image_identity", "the image id is not a sha256 digest"));
    }
    if args.is_empty() || args.iter().any(|arg| arg.chars().any(char::is_control)) {
        return Err(GuestError::new("invalid_entry", "the guest command is invalid"));
    }
    let mut command = vec![
        "run".to_owned(),
        "--rm".to_owned(),
        "--pull=never".to_owned(),
        "--network=none".to_owned(),
        "--user".to_owned(),
        format!("{GUEST_UID}:{GUEST_UID}"),
        image_id.to_owned(),
    ];
    command.extend(args);
    let mut spec = CommandSpec::new(RunnerAction::Query, Program::Podman)
        .args(command)
        .timeout(timeout);
    spec = spec
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default());
    if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
        spec = spec.env("XDG_RUNTIME_DIR", value);
    }
    runner::run(&spec).await.map_err(|error| match error {
        runner::RunnerError::Timeout => GuestError::new("provider_timeout", "the inspection exceeded its deadline"),
        _ => GuestError::new("provider_unavailable", "the inspection could not run"),
    })
}

fn selinux_active() -> bool {
    #[cfg(debug_assertions)]
    if let Some(value) = std::env::var_os("AIO_GUEST_SELINUX") {
        return value == "1";
    }
    Path::new("/sys/fs/selinux").exists()
}

/// SELinux denies a container every mounted host folder unless its label is
/// disabled. Relabelling the folders instead would change the user's own files.
fn mounted_folder_arguments(selinux: bool) -> Vec<String> {
    if selinux {
        vec!["--security-opt".to_owned(), "label=disable".to_owned()]
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone)]
pub struct InstallerMount {
    pub source: PathBuf,
    pub target: String,
    pub read_only: bool,
}

/// Create a labeled installer container for an explicit profile and mount set.
pub async fn create_installer(
    profile: &GuestProfile,
    image_id: &str,
    operation_key: &str,
    installation_key: &str,
    mounts: &[InstallerMount],
) -> Result<String, GuestError> {
    create_installer_with(profile, image_id, operation_key, installation_key, mounts, false).await
}

pub async fn create_installer_with(
    profile: &GuestProfile,
    image_id: &str,
    operation_key: &str,
    installation_key: &str,
    mounts: &[InstallerMount],
    host_network: bool,
) -> Result<String, GuestError> {
    if !valid_image_id(image_id) {
        return Err(GuestError::new("image_identity", "the image id is not a sha256 digest"));
    }
    let name = container_name("installer", operation_key, installation_key)?;
    let mut args = vec![
        "create".to_owned(),
        "--name".to_owned(),
        name.clone(),
        "--pull=never".to_owned(),
        "--user".to_owned(),
        "0:0".to_owned(),
        if host_network {
            "--network=host".to_owned()
        } else {
            "--network=none".to_owned()
        },
        "--workdir".to_owned(),
        GUEST_HOME.to_owned(),
    ];
    args.extend(mounted_folder_arguments(selinux_active()));
    for mount in mounts {
        if !mount.source.exists() {
            return Err(GuestError::new(
                "storage_failed",
                "an installer mount source is missing",
            ));
        }
        if !mount.target.starts_with("/home/ubuntu/") {
            return Err(GuestError::new(
                "invalid_mount",
                "an installer mount target is outside the guest home",
            ));
        }
        args.push("--volume".to_owned());
        args.push(format!(
            "{}:{}{}",
            mount.source.display(),
            mount.target,
            if mount.read_only { ":ro" } else { ":rw" }
        ));
    }
    for (key, value) in labels_for(profile, operation_key, installation_key, "installer") {
        args.push("--label".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.push(image_id.to_owned());
    args.push("/bin/sleep".to_owned());
    args.push("3600".to_owned());
    let output = podman(RunnerAction::Install, args).await?;
    checked(output, "installer_create_failed")?;
    Ok(name)
}

pub async fn create_builder(
    profile: &GuestProfile,
    image_id: &str,
    operation_key: &str,
    installation_key: &str,
    scratch: &Path,
) -> Result<String, GuestError> {
    if !valid_image_id(image_id) {
        return Err(GuestError::new("image_identity", "the image id is not a sha256 digest"));
    }
    if !scratch.exists() {
        return Err(GuestError::new("storage_failed", "the builder scratch is missing"));
    }
    let name = container_name("builder", operation_key, installation_key)?;
    let mut args = vec![
        "create".to_owned(),
        "--name".to_owned(),
        name.clone(),
        "--pull=never".to_owned(),
        "--network=none".to_owned(),
        "--user".to_owned(),
        "1000:1000".to_owned(),
        "--userns=keep-id:uid=1000,gid=1000".to_owned(),
        "--security-opt".to_owned(),
        "no-new-privileges".to_owned(),
        "--cap-drop".to_owned(),
        "ALL".to_owned(),
        "--memory".to_owned(),
        "512m".to_owned(),
        "--cpus".to_owned(),
        "1".to_owned(),
        "--pids-limit".to_owned(),
        "128".to_owned(),
        "--read-only".to_owned(),
        "--tmpfs".to_owned(),
        "/tmp:rw,size=64m".to_owned(),
        "--volume".to_owned(),
        format!("{}:/home/builder/build:rw", scratch.display()),
        "--workdir".to_owned(),
        "/home/builder/build".to_owned(),
    ];
    args.extend(mounted_folder_arguments(selinux_active()));
    for (key, value) in labels_for(profile, operation_key, installation_key, "builder") {
        args.push("--label".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.push(image_id.to_owned());
    args.push("/bin/sleep".to_owned());
    args.push("3600".to_owned());
    let output = podman(RunnerAction::Install, args).await?;
    checked(output, "builder_create_failed")?;
    Ok(name)
}

pub async fn container_memory_peak(name: &str) -> Option<u64> {
    let output = podman(
        RunnerAction::Inspect,
        [
            "inspect".to_owned(),
            "--format".to_owned(),
            "{{.State.CgroupPath}}".to_owned(),
            name.to_owned(),
        ],
    )
    .await
    .ok()?;
    if output.code != Some(0) {
        return None;
    }
    let path = output.stdout.trim();
    if path.is_empty() || path.contains("..") {
        return None;
    }
    std::fs::read_to_string(format!("/sys/fs/cgroup{path}/memory.peak"))
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
}

pub async fn start_container(name: &str) -> Result<(), GuestError> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(GuestError::new("invalid_label", "the container name is invalid"));
    }
    let output = podman(RunnerAction::Install, ["start".to_owned(), name.to_owned()]).await?;
    checked(output, "installer_start_failed")?;
    Ok(())
}

/// Run one exact argument vector inside a labeled container.
pub async fn exec_container(
    name: &str,
    args: Vec<String>,
    timeout: Duration,
) -> Result<runner::RunnerOutput, GuestError> {
    exec_container_with_log(name, args, timeout, None).await
}

pub async fn exec_container_with_log(
    name: &str,
    args: Vec<String>,
    timeout: Duration,
    log_path: Option<&Path>,
) -> Result<runner::RunnerOutput, GuestError> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(GuestError::new("invalid_label", "the container name is invalid"));
    }
    if args.is_empty() || args.iter().any(|arg| arg.chars().any(char::is_control)) {
        return Err(GuestError::new("invalid_entry", "the guest command is invalid"));
    }
    let mut command = vec!["exec".to_owned(), name.to_owned()];
    command.extend(args);
    let mut spec = CommandSpec::new(RunnerAction::Install, Program::Podman)
        .args(command)
        .timeout(timeout);
    spec = spec
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default());
    if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
        spec = spec.env("XDG_RUNTIME_DIR", value);
    }
    Box::pin(runner::run_with_log(&spec, log_path))
        .await
        .map_err(|error| match error {
            runner::RunnerError::Timeout => {
                GuestError::new("provider_timeout", "the guest command exceeded its deadline")
            }
            _ => GuestError::new("provider_unavailable", "the guest command could not run"),
        })
}

pub async fn remove_container(name: &str) -> Result<(), GuestError> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(GuestError::new("invalid_label", "the container name is invalid"));
    }
    // Package tools create private directories under the guest home as their own
    // service users; hand them back to the host user so the staging tree can be
    // removed after the container exits. Best effort: stopped or mountless
    // containers simply skip it.
    let _ = podman_with_timeout(
        RunnerAction::Install,
        [
            "exec".to_owned(),
            name.to_owned(),
            "chown".to_owned(),
            "-R".to_owned(),
            "0:0".to_owned(),
            "/home/ubuntu/aio".to_owned(),
        ],
        Duration::from_secs(120),
    )
    .await;
    let output = podman_with_timeout(
        RunnerAction::RemoveOwned,
        ["rm".to_owned(), "--force".to_owned(), name.to_owned()],
        Duration::from_secs(120),
    )
    .await?;
    if output.code == Some(0) || output.stderr.contains("no such container") {
        Ok(())
    } else {
        Err(GuestError::new(
            "remove_failed",
            "the transient container could not be removed",
        ))
    }
}

pub async fn stop_instance(name: &str) -> Result<(), GuestError> {
    let output = podman(RunnerAction::RemoveOwned, ["stop".to_owned(), name.to_owned()]).await?;
    if output.code == Some(0) || output.stderr.contains("no such container") {
        Ok(())
    } else {
        Err(GuestError::new(
            "remove_failed",
            "the guest instance could not be stopped",
        ))
    }
}

pub async fn commit_image(
    container: &str,
    operation_key: &str,
    installation_key: &str,
    generation: u32,
) -> Result<GuestImage, GuestError> {
    commit_image_for(profile(), container, operation_key, installation_key, generation).await
}

pub async fn commit_image_for(
    profile: &GuestProfile,
    container: &str,
    operation_key: &str,
    installation_key: &str,
    generation: u32,
) -> Result<GuestImage, GuestError> {
    let tag = image_tag(installation_key, generation)?;
    let mut args = vec![
        "commit".to_owned(),
        "--pause=false".to_owned(),
        "--format".to_owned(),
        "oci".to_owned(),
    ];
    for (key, value) in labels_for(profile, operation_key, installation_key, "installed") {
        args.push("--change".to_owned());
        args.push(format!("LABEL {key}={value}"));
    }
    args.push(container.to_owned());
    args.push(tag.clone());
    let output = podman_with_timeout(RunnerAction::Install, args, Duration::from_secs(300)).await?;
    let id = checked(output, "image_commit_failed")?;
    verify_image(
        &tag,
        &format!("sha256:{}", id.trim()),
        &labels_for(profile, operation_key, installation_key, "installed"),
    )
    .await
}

async fn stopped_instances(installation_key: &str) -> Result<Vec<String>, GuestError> {
    let output = podman(
        RunnerAction::Query,
        [
            "ps".to_owned(),
            "-a".to_owned(),
            "--filter".to_owned(),
            format!("label={}={}", label_key("installation"), installation_key),
            "--format".to_owned(),
            "{{.Names}}".to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "observe_failed")?;
    Ok(output.lines().map(str::to_owned).collect())
}

pub async fn running_instances(installation_key: &str) -> Result<Vec<GuestInstance>, GuestError> {
    let output = podman(
        RunnerAction::Query,
        [
            "ps".to_owned(),
            "--filter".to_owned(),
            format!("label={}={}", label_key("installation"), installation_key),
            "--format".to_owned(),
            "{{.ID}}|{{.Names}}|{{.Image}}".to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "observe_failed")?;
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            Some(GuestInstance {
                container_id: parts.next()?.to_owned(),
                name: parts.next()?.to_owned(),
                image_id: parts.next()?.to_owned(),
            })
        })
        .collect())
}

pub async fn image_layers(image_id: &str) -> Result<Vec<String>, GuestError> {
    let output = podman(
        RunnerAction::Inspect,
        [
            "image".to_owned(),
            "inspect".to_owned(),
            "--format".to_owned(),
            "{{json .RootFS.Layers}}".to_owned(),
            image_id.to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "image_missing")?;
    serde_json::from_str::<Vec<String>>(&output)
        .map_err(|_| GuestError::new("invalid_engine_output", "the image layers are invalid"))
}

pub async fn remove_image(image_id: &str, installation_key: &str) -> Result<(), GuestError> {
    if !valid_image_id(image_id) {
        return Err(GuestError::new("image_identity", "the image id is not a sha256 digest"));
    }
    if !running_instances(installation_key).await?.is_empty() {
        return Err(GuestError::new("in_use", "a guest instance is still running"));
    }
    for name in stopped_instances(installation_key).await? {
        let output = podman_with_timeout(
            RunnerAction::RemoveOwned,
            ["rm".to_owned(), "-f".to_owned(), name],
            Duration::from_secs(120),
        )
        .await?;
        if output.code != Some(0) {
            return Err(GuestError::new(
                "remove_failed",
                "a stopped guest container could not be removed",
            ));
        }
    }
    let output = podman_with_timeout(
        RunnerAction::RemoveOwned,
        ["image".to_owned(), "rm".to_owned(), image_id.to_owned()],
        Duration::from_secs(300),
    )
    .await?;
    if output.code != Some(0) {
        return Err(GuestError::new(
            "remove_failed",
            "the derived image could not be removed",
        ));
    }
    if image_exists(image_id).await {
        return Err(GuestError::new("remove_failed", "the derived image is still present"));
    }
    Ok(())
}

/// Synchronous receipt-bound image verification for the launch path.
pub fn verify_image_sync(
    reference: &str,
    expected_id: &str,
    expected: &[(String, String)],
) -> Result<GuestImage, GuestError> {
    if !valid_image_id(expected_id) {
        return Err(GuestError::new("image_identity", "the receipt image id is invalid"));
    }
    let mut command = std::process::Command::new(Program::Podman.executable());
    command
        .args([
            "image".to_owned(),
            "inspect".to_owned(),
            "--format".to_owned(),
            "{{json .}}".to_owned(),
            reference.to_owned(),
        ])
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default());
    if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
        command.env("XDG_RUNTIME_DIR", value);
    }
    let output = command
        .output()
        .map_err(|error| GuestError::new("provider_unavailable", error.to_string()))?;
    if !output.status.success() {
        let missing = podman_sync(vec!["image".to_owned(), "exists".to_owned(), reference.to_owned()])?;
        return Err(if missing.status.code() == Some(1) {
            GuestError::new(
                "missing_image",
                "the container image of this app is missing; check the app",
            )
        } else {
            GuestError::new("provider_unavailable", "Podman did not answer; try again")
        });
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| GuestError::new("invalid_engine_output", "the image JSON is invalid"))?;
    let id = value
        .get("Id")
        .and_then(|v| v.as_str())
        .and_then(normalize_image_id)
        .ok_or_else(|| GuestError::new("invalid_engine_output", "the image id is missing"))?;
    let labels: std::collections::BTreeMap<String, String> = value
        .get("Labels")
        .and_then(|v| v.as_object())
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    if id != expected_id {
        return Err(GuestError::new(
            "image_identity",
            "the image id does not match the receipt",
        ));
    }
    for (key, value) in expected {
        if labels.get(key) != Some(value) {
            return Err(GuestError::new("image_identity", "the image labels do not match"));
        }
    }
    Ok(GuestImage {
        id,
        reference: reference.to_owned(),
        size: value.get("Size").and_then(|v| v.as_u64()).unwrap_or(0),
        labels,
        parent: value.get("Parent").and_then(|v| v.as_str()).map(str::to_owned),
    })
}

pub async fn owned_containers(operation_key: &str) -> Result<Vec<GuestInstance>, GuestError> {
    let output = podman(
        RunnerAction::Query,
        [
            "ps".to_owned(),
            "-a".to_owned(),
            "--filter".to_owned(),
            format!("label={}={}", label_key("operation"), operation_key),
            "--format".to_owned(),
            "{{.ID}}|{{.Names}}|{{.Image}}".to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "observe_failed")?;
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            Some(GuestInstance {
                container_id: parts.next()?.to_owned(),
                name: parts.next()?.to_owned(),
                image_id: parts.next()?.to_owned(),
            })
        })
        .collect())
}

pub async fn owned_images(operation_key: &str) -> Result<Vec<GuestImage>, GuestError> {
    let output = podman(
        RunnerAction::Query,
        [
            "images".to_owned(),
            "--filter".to_owned(),
            format!("label={}={}", label_key("operation"), operation_key),
            "--format".to_owned(),
            "{{.ID}}".to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "observe_failed")?;
    let mut images = Vec::new();
    for id in output.lines().filter(|line| !line.trim().is_empty()) {
        let image = inspect_image(id.trim()).await?;
        if image.labels.get(&label_key("operation")) != Some(&operation_key.to_owned()) {
            return Err(GuestError::new("label_mismatch", "an owned image label does not match"));
        }
        images.push(image);
    }
    Ok(images)
}

/// Recover only containers/images carrying one exact operation label.
pub async fn remove_owned(operation_key: &str) -> Result<(usize, usize), GuestError> {
    let containers = owned_containers(operation_key).await?;
    for container in &containers {
        let output = podman_with_timeout(
            RunnerAction::RemoveOwned,
            ["rm".to_owned(), "--force".to_owned(), container.container_id.clone()],
            Duration::from_secs(120),
        )
        .await?;
        if output.code != Some(0) {
            return Err(GuestError::new(
                "remove_failed",
                "an owned container could not be removed",
            ));
        }
    }
    let images = owned_images(operation_key).await?;
    for image in &images {
        let output = podman_with_timeout(
            RunnerAction::RemoveOwned,
            ["image".to_owned(), "rm".to_owned(), image.id.clone()],
            Duration::from_secs(300),
        )
        .await?;
        if output.code != Some(0) {
            return Err(GuestError::new("remove_failed", "an owned image could not be removed"));
        }
    }
    if !owned_containers(operation_key).await?.is_empty() || !owned_images(operation_key).await?.is_empty() {
        return Err(GuestError::new("remove_failed", "owned guest state is still present"));
    }
    Ok((containers.len(), images.len()))
}

#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub image_id: String,
    pub operation_key: String,
    pub installation_key: String,
    pub home: PathBuf,
    pub executable: Vec<String>,
    pub arguments: Vec<String>,
}

#[derive(Debug)]
pub struct GuestLaunched {
    pub child: std::process::Child,
    pub name: String,
}

impl GuestLaunched {
    pub fn wait(mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.wait()
    }
}

pub fn launch(spec: &LaunchSpec) -> Result<GuestLaunched, GuestError> {
    launch_for(profile(), spec)
}

#[derive(Debug, Clone, Default)]
struct NvidiaHost {
    libraries: Vec<PathBuf>,
    data_files: Vec<PathBuf>,
    binaries: Vec<PathBuf>,
}

impl NvidiaHost {
    fn detect() -> Self {
        if !Path::new("/dev/nvidiactl").exists() && !Path::new("/dev/nvidia0").exists() {
            return Self::default();
        }
        let prefixes = [
            "libcuda.so",
            "libnvidia-",
            "libnvcuvid.so",
            "libnvoptix.so",
            "libegl_nvidia",
            "libgles2_nvidia",
            "libglx_nvidia",
        ];
        let mut libraries = Vec::new();
        for dir in ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"] {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    prefixes.iter().any(|prefix| name.starts_with(prefix)) && entry.path().is_file()
                })
                .map(|entry| entry.path())
                .collect();
            found.sort();
            libraries.extend(found);
        }
        libraries.sort();
        libraries.dedup();
        let data_files = [
            "/usr/share/glvnd/egl_vendor.d/10_nvidia.json",
            "/usr/share/vulkan/icd.d/nvidia_icd.json",
            "/usr/share/vulkan/implicit_layer.d/nvidia_layers.json",
        ]
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .collect();
        let binaries = [
            "/usr/bin/nvidia-smi",
            "/usr/bin/nvidia-persistenced",
            "/usr/bin/nvidia-modprobe",
            "/usr/bin/nvidia-settings",
        ]
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .collect();
        Self {
            libraries,
            data_files,
            binaries,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct LaunchHost {
    home: Option<PathBuf>,
    runtime_dir: Option<PathBuf>,
    wayland_display: Option<String>,
    display: Option<String>,
    xauthority: Option<PathBuf>,
    system_dbus: Option<PathBuf>,
    machine_id: Option<PathBuf>,
    localtime: Option<PathBuf>,
    tmp: Option<PathBuf>,
    media_user: Option<PathBuf>,
    media: Option<PathBuf>,
    mnt: Option<PathBuf>,
    sys_usb: Option<PathBuf>,
    usb: Option<PathBuf>,
    cups: Option<PathBuf>,
    avahi: Option<PathBuf>,
    devices: Vec<PathBuf>,
    nvidia: NvidiaHost,
    pulse: bool,
    selinux: bool,
    xdg_current_desktop: Option<String>,
    xdg_session_type: Option<String>,
    lang: Option<String>,
}

impl LaunchHost {
    fn detect() -> Self {
        let env_path = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let existing = |path: PathBuf| path.exists().then_some(path);
        let runtime_dir = env_path("XDG_RUNTIME_DIR").and_then(existing);
        let mut devices = Vec::new();
        for path in ["/dev/dri", "/dev/snd"] {
            if Path::new(path).exists() {
                devices.push(PathBuf::from(path));
            }
        }
        for prefix in ["video", "nvidia"] {
            if let Ok(entries) = std::fs::read_dir("/dev") {
                let mut nodes: Vec<PathBuf> = entries
                    .flatten()
                    .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
                    .map(|entry| entry.path())
                    .collect();
                nodes.sort();
                devices.extend(nodes);
            }
        }
        let user = std::env::var("USER").ok().filter(|value| !value.is_empty());
        let media_user = user
            .as_ref()
            .and_then(|user| existing(PathBuf::from(format!("/run/media/{user}"))));
        Self {
            home: env_path("HOME").and_then(existing),
            pulse: runtime_dir
                .as_ref()
                .is_some_and(|dir| dir.join("pulse/native").exists()),
            runtime_dir,
            wayland_display: std::env::var("WAYLAND_DISPLAY").ok().filter(|value| !value.is_empty()),
            display: std::env::var("DISPLAY").ok().filter(|value| !value.is_empty()),
            xauthority: env_path("XAUTHORITY").and_then(existing),
            system_dbus: existing(PathBuf::from("/run/dbus/system_bus_socket")),
            machine_id: existing(PathBuf::from("/etc/machine-id")),
            localtime: existing(PathBuf::from("/etc/localtime")),
            tmp: existing(PathBuf::from("/tmp")),
            media_user,
            media: existing(PathBuf::from("/media")),
            mnt: existing(PathBuf::from("/mnt")),
            sys_usb: existing(PathBuf::from("/sys/bus/usb")),
            usb: existing(PathBuf::from("/dev/bus/usb")),
            cups: existing(PathBuf::from("/run/cups/cups.sock")),
            avahi: existing(PathBuf::from("/run/avahi-daemon/socket")),
            devices,
            nvidia: NvidiaHost::detect(),
            selinux: selinux_active(),
            xdg_current_desktop: std::env::var("XDG_CURRENT_DESKTOP")
                .ok()
                .filter(|value| !value.is_empty()),
            xdg_session_type: std::env::var("XDG_SESSION_TYPE").ok().filter(|value| !value.is_empty()),
            lang: std::env::var("LANG").ok().filter(|value| !value.is_empty()),
        }
    }
}

fn launch_container_arguments(profile: &GuestProfile, spec: &LaunchSpec, host: &LaunchHost, name: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "create",
        "--name",
        name,
        "--pull=never",
        "--network=host",
        "--user",
        "1000:1000",
        "--userns=keep-id:uid=1000,gid=1000",
        "--group-add",
        "keep-groups",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.extend(mounted_folder_arguments(host.selinux));
    fn push_env(args: &mut Vec<String>, key: &str, value: &str) {
        args.push("--env".to_owned());
        args.push(format!("{key}={value}"));
    }
    fn push_volume(args: &mut Vec<String>, source: &Path, target: &str, mode: &str) {
        args.push("--volume".to_owned());
        args.push(format!("{}:{target}:{mode}", source.display()));
    }
    let home_target = host
        .home
        .as_ref()
        .map(|home| home.display().to_string())
        .unwrap_or_else(|| GUEST_HOME.to_owned());
    push_env(&mut args, "HOME", &home_target);
    push_env(&mut args, "USER", "ubuntu");
    push_env(&mut args, "LOGNAME", "ubuntu");
    if let Some(lang) = &host.lang {
        push_env(&mut args, "LANG", lang);
    }
    if let Some(desktop) = &host.xdg_current_desktop {
        push_env(&mut args, "XDG_CURRENT_DESKTOP", desktop);
    }
    if let Some(session) = &host.xdg_session_type {
        push_env(&mut args, "XDG_SESSION_TYPE", session);
    }
    if let Some(home) = &host.home {
        push_volume(&mut args, home, GUEST_HOME, "rw");
        if home != Path::new(GUEST_HOME) {
            push_volume(&mut args, home, &home.display().to_string(), "rw");
        }
    } else {
        push_volume(&mut args, &spec.home, GUEST_HOME, "rw");
    }
    if let Some(runtime) = &host.runtime_dir {
        push_env(&mut args, "XDG_RUNTIME_DIR", "/run/user/1000");
        push_volume(&mut args, runtime, "/run/user/1000", "rw");
        push_env(&mut args, "DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus");
        if host.pulse {
            push_env(&mut args, "PULSE_SERVER", "unix:/run/user/1000/pulse/native");
        }
        if let Some(display) = &host.wayland_display {
            push_env(&mut args, "WAYLAND_DISPLAY", display);
        }
    }
    if let Some(socket) = &host.system_dbus {
        push_volume(&mut args, socket, &socket.display().to_string(), "rw");
        push_env(
            &mut args,
            "DBUS_SYSTEM_BUS_ADDRESS",
            &format!("unix:path={}", socket.display()),
        );
    }
    if let Some(path) = &host.machine_id {
        push_volume(&mut args, path, "/etc/machine-id", "ro");
    }
    if let Some(path) = &host.localtime {
        push_volume(&mut args, path, "/etc/localtime", "ro");
    }
    if let Some(path) = &host.tmp {
        push_volume(&mut args, path, "/tmp", "rw");
    }
    if let Some(path) = &host.media_user {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
    }
    if let Some(path) = &host.media {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
    }
    if let Some(path) = &host.mnt {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
    }
    if let Some(path) = &host.sys_usb {
        push_volume(&mut args, path, &path.display().to_string(), "ro");
    }
    if let Some(path) = &host.usb {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
    }
    if let Some(path) = &host.cups {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
        push_env(&mut args, "CUPS_SERVER", &path.display().to_string());
    }
    if let Some(path) = &host.avahi {
        push_volume(&mut args, path, &path.display().to_string(), "rw");
    }
    for device in &host.devices {
        args.push("--device".to_owned());
        args.push(device.display().to_string());
    }
    if !host.nvidia.libraries.is_empty() {
        for library in &host.nvidia.libraries {
            let target = format!(
                "/run/host/nvidia/lib/{}",
                library.file_name().unwrap_or_default().to_string_lossy()
            );
            push_volume(&mut args, library, &target, "ro");
        }
        push_env(&mut args, "LD_LIBRARY_PATH", "/run/host/nvidia/lib");
    }
    for path in &host.nvidia.data_files {
        push_volume(&mut args, path, &path.display().to_string(), "ro");
    }
    for path in &host.nvidia.binaries {
        push_volume(&mut args, path, &path.display().to_string(), "ro");
    }
    if let Some(display) = &host.display
        && Path::new("/tmp/.X11-unix").exists()
    {
        args.push("--ipc=host".to_owned());
        push_env(&mut args, "DISPLAY", display);
        push_volume(&mut args, Path::new("/tmp/.X11-unix"), "/tmp/.X11-unix", "rw");
        if let Some(authority) = &host.xauthority {
            push_env(&mut args, "XAUTHORITY", "/tmp/.Xauthority");
            push_volume(&mut args, authority, "/tmp/.Xauthority", "ro");
        }
    } else {
        // Podman's 64 MB default crashes Chromium-based apps.
        args.push("--shm-size=1g".to_owned());
    }
    for (key, value) in labels_for(profile, &spec.operation_key, &spec.installation_key, "app") {
        args.push("--label".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.push(spec.image_id.clone());
    args.push("/bin/sleep".to_owned());
    args.push("2147483647".to_owned());
    args
}

fn launch_exec_arguments(name: &str, executable: &[String], arguments: &[String]) -> Vec<String> {
    let mut args = vec!["exec".to_owned(), name.to_owned()];
    args.extend(executable.iter().cloned());
    args.extend(arguments.iter().cloned());
    args
}

fn podman_sync(args: Vec<String>) -> Result<std::process::Output, GuestError> {
    let mut command = std::process::Command::new(Program::Podman.executable());
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("XDG_RUNTIME_DIR", std::env::var("XDG_RUNTIME_DIR").unwrap_or_default())
        .args(&args);
    command
        .output()
        .map_err(|error| GuestError::new("provider_unavailable", error.to_string()))
}

fn existing_app_container(
    profile: &GuestProfile,
    spec: &LaunchSpec,
    name: &str,
) -> Result<Option<std::process::Output>, GuestError> {
    let output = podman_sync(vec![
        "container".to_owned(),
        "inspect".to_owned(),
        "--format".to_owned(),
        "{{.Image}}|{{json .Config.Labels}}".to_owned(),
        name.to_owned(),
    ])?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (image, labels_json) = text
        .trim()
        .split_once('|')
        .ok_or_else(|| GuestError::new("invalid_engine_output", "the guest container metadata is invalid"))?;
    let labels: std::collections::BTreeMap<String, String> = serde_json::from_str(labels_json)
        .map_err(|_| GuestError::new("invalid_engine_output", "the guest container labels are invalid"))?;
    for (key, value) in labels_for(profile, &spec.operation_key, &spec.installation_key, "app") {
        if labels.get(&key) != Some(&value) {
            return Err(GuestError::new(
                "container_identity",
                "an existing guest container does not match this installation",
            ));
        }
    }
    let expected = spec.image_id.trim_start_matches("sha256:");
    if image != expected {
        return Err(GuestError::new(
            "image_identity",
            "the guest container was created from a different image",
        ));
    }
    Ok(Some(output))
}

pub fn launch_for(profile: &GuestProfile, spec: &LaunchSpec) -> Result<GuestLaunched, GuestError> {
    if !valid_image_id(&spec.image_id) {
        return Err(GuestError::new("image_identity", "the image id is not a sha256 digest"));
    }
    if spec.executable.is_empty() || spec.executable.iter().any(|part| part.chars().any(char::is_control)) {
        return Err(GuestError::new("invalid_entry", "the guest executable is invalid"));
    }
    if spec.arguments.iter().any(|part| part.chars().any(char::is_control)) {
        return Err(GuestError::new("invalid_entry", "a guest file argument is invalid"));
    }
    std::fs::create_dir_all(&spec.home).map_err(|error| GuestError::new("storage_failed", error.to_string()))?;
    std::fs::set_permissions(&spec.home, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .map_err(|error| GuestError::new("storage_failed", error.to_string()))?;
    let name = container_name("app", &spec.operation_key, &spec.installation_key)?;
    let host = LaunchHost::detect();
    let existing = existing_app_container(profile, spec, &name)?;
    if existing.is_none() {
        let arguments = launch_container_arguments(profile, spec, &host, &name);
        let created = podman_sync(arguments)?;
        if !created.status.success() {
            return Err(GuestError::new(
                "launch_failed",
                format!(
                    "the guest app container could not be created: {}",
                    String::from_utf8_lossy(&created.stderr).trim()
                ),
            ));
        }
    }
    let started = podman_sync(vec!["start".to_owned(), name.clone()])?;
    if !started.status.success() {
        if existing.is_none() {
            let _ = podman_sync(vec!["rm".to_owned(), "--force".to_owned(), name.clone()]);
        }
        return Err(GuestError::new(
            "launch_failed",
            format!(
                "the guest app container could not be started: {}",
                String::from_utf8_lossy(&started.stderr).trim()
            ),
        ));
    }
    let arguments = launch_exec_arguments(&name, &spec.executable, &spec.arguments);
    let mut command = std::process::Command::new(Program::Podman.executable());
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("XDG_RUNTIME_DIR", std::env::var("XDG_RUNTIME_DIR").unwrap_or_default())
        .args(&arguments);
    command
        .spawn()
        .map_err(|error| GuestError::new("launch_failed", error.to_string()))
        .map(|child| GuestLaunched { child, name })
}

/// Force-remove any persistent app container owned by one installation.
pub async fn remove_app_container(installation_key: &str) -> Result<(), GuestError> {
    let output = podman(
        RunnerAction::Query,
        [
            "ps".to_owned(),
            "-a".to_owned(),
            "--filter".to_owned(),
            format!("label={}={}", label_key("installation"), installation_key),
            "--filter".to_owned(),
            format!("label={}=app", label_key("role")),
            "--format".to_owned(),
            "{{.Names}}".to_owned(),
        ],
    )
    .await?;
    let output = checked(output, "observe_failed")?;
    for name in output.lines().map(str::trim).filter(|name| !name.is_empty()) {
        let removed = podman(
            RunnerAction::RemoveOwned,
            ["rm".to_owned(), "--force".to_owned(), name.to_owned()],
        )
        .await?;
        if removed.code != Some(0) && !removed.stderr.contains("no such container") {
            return Err(GuestError::new(
                "remove_failed",
                "the guest app container could not be removed",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_and_label_contract_is_typed() {
        assert_eq!(profile().id, PROFILE);
        assert_eq!(profile().guest_arch, "amd64");
        assert!(valid_image_id(&profile().verified_test_image_digest));
        assert_eq!(
            labels("a".repeat(32).as_str(), "b".repeat(32).as_str(), "launch")
                .iter()
                .map(|(key, _)| key.as_str())
                .collect::<Vec<_>>(),
            vec![
                "io.aiopac.manager",
                "io.aiopac.profile",
                "io.aiopac.profileDigest",
                "io.aiopac.operation",
                "io.aiopac.installation",
                "io.aiopac.role",
            ]
        );
        assert!(container_name("installer", &"a".repeat(32), &"b".repeat(32)).is_ok());
        assert!(container_name("shell", &"a".repeat(32), &"b".repeat(32)).is_err());
        assert!(
            image_tag(&"b".repeat(32), 1)
                .unwrap()
                .starts_with("localhost/aio-guest-")
        );
    }

    #[test]
    fn capability_reasons_are_specific() {
        let good = r#"{"host":{"security":{"rootless":true},"arch":"amd64"},"store":{"graphDriverName":"overlay"}}"#;
        assert!(capability_from("5.8.6", good, true).available);
        let rootful =
            r#"{"host":{"security":{"rootless":false},"arch":"amd64"},"store":{"graphDriverName":"overlay"}}"#;
        assert_eq!(
            capability_from("5.8.6", rootful, true).reason_code,
            Some("rootless_required")
        );
        let storage = r#"{"host":{"security":{"rootless":true},"arch":"amd64"},"store":{"graphDriverName":"vfs"}}"#;
        assert_eq!(
            capability_from("5.8.6", storage, true).reason_code,
            Some("unsupported_storage")
        );
        let arch = r#"{"host":{"security":{"rootless":true},"arch":"arm64"},"store":{"graphDriverName":"overlay"}}"#;
        assert_eq!(capability_from("5.8.6", arch, true).reason_code, Some("wrong_arch"));
        assert_eq!(
            capability_from("5.8.6", good, false).reason_code,
            Some("gui_unavailable")
        );
    }

    #[test]
    fn launch_arguments_integrate_host_desktop() {
        let host = LaunchHost {
            home: Some(PathBuf::from("/home/kp")),
            runtime_dir: Some(PathBuf::from("/run/user/1000")),
            wayland_display: Some("wayland-0".to_owned()),
            system_dbus: Some(PathBuf::from("/run/dbus/system_bus_socket")),
            machine_id: Some(PathBuf::from("/etc/machine-id")),
            tmp: Some(PathBuf::from("/tmp")),
            media_user: Some(PathBuf::from("/run/media/kp")),
            media: Some(PathBuf::from("/media")),
            mnt: Some(PathBuf::from("/mnt")),
            sys_usb: Some(PathBuf::from("/sys/bus/usb")),
            usb: Some(PathBuf::from("/dev/bus/usb")),
            cups: Some(PathBuf::from("/run/cups/cups.sock")),
            avahi: Some(PathBuf::from("/run/avahi-daemon/socket")),
            devices: vec![PathBuf::from("/dev/dri"), PathBuf::from("/dev/snd")],
            nvidia: NvidiaHost {
                libraries: vec![PathBuf::from("/usr/lib/x86_64-linux-gnu/libcuda.so.1")],
                data_files: vec![PathBuf::from("/usr/share/glvnd/egl_vendor.d/10_nvidia.json")],
                binaries: vec![PathBuf::from("/usr/bin/nvidia-smi")],
            },
            pulse: true,
            selinux: true,
            xdg_current_desktop: Some("KDE".to_owned()),
            xdg_session_type: Some("wayland".to_owned()),
            lang: Some("en_US.UTF-8".to_owned()),
            ..LaunchHost::default()
        };
        let spec = LaunchSpec {
            image_id: profile().verified_test_image_digest.clone(),
            operation_key: "a".repeat(32),
            installation_key: "b".repeat(32),
            home: PathBuf::from("/tmp/private-home"),
            executable: vec!["/usr/bin/desk-clock".to_owned()],
            arguments: vec!["/home/kp/Documents/report.pdf".to_owned()],
        };
        let name = container_name("app", &spec.operation_key, &spec.installation_key).unwrap();
        let args = launch_container_arguments(profile(), &spec, &host, &name);
        let joined = args.join(" ");
        assert_eq!(args[0], "create");
        assert!(!joined.contains("--rm"));
        assert!(joined.contains("--network=host"));
        assert!(!joined.contains("--network=none"));
        assert!(joined.contains("--volume /home/kp:/home/ubuntu:rw"));
        assert!(joined.contains("--volume /home/kp:/home/kp:rw"));
        assert!(joined.contains("--env HOME=/home/kp"));
        assert!(joined.contains("--volume /run/user/1000:/run/user/1000:rw"));
        assert!(joined.contains("--env XDG_RUNTIME_DIR=/run/user/1000"));
        assert!(joined.contains("--env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus"));
        assert!(joined.contains("--env DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/dbus/system_bus_socket"));
        assert!(joined.contains("--env WAYLAND_DISPLAY=wayland-0"));
        assert!(joined.contains("--env PULSE_SERVER=unix:/run/user/1000/pulse/native"));
        assert!(joined.contains("--volume /tmp:/tmp:rw"));
        assert!(joined.contains("--volume /run/media/kp:/run/media/kp:rw"));
        assert!(joined.contains("--volume /media:/media:rw"));
        assert!(joined.contains("--volume /mnt:/mnt:rw"));
        assert!(joined.contains("--volume /sys/bus/usb:/sys/bus/usb:ro"));
        assert!(joined.contains("--device /dev/dri"));
        assert!(joined.contains("--device /dev/snd"));
        assert!(joined.contains("--volume /run/cups/cups.sock:/run/cups/cups.sock:rw"));
        assert!(joined.contains("--volume /dev/bus/usb:/dev/bus/usb:rw"));
        assert!(
            joined.contains("--volume /usr/lib/x86_64-linux-gnu/libcuda.so.1:/run/host/nvidia/lib/libcuda.so.1:ro")
        );
        assert!(joined.contains("--env LD_LIBRARY_PATH=/run/host/nvidia/lib"));
        assert!(joined.contains("--volume /usr/bin/nvidia-smi:/usr/bin/nvidia-smi:ro"));
        assert!(joined.contains("--security-opt label=disable"));
        assert!(joined.contains("--shm-size=1g"));
        assert!(joined.contains("--label io.aiopac.role=app"));
        assert!(args.ends_with(&[
            profile().verified_test_image_digest.clone(),
            "/bin/sleep".to_owned(),
            "2147483647".to_owned()
        ]));
        assert_eq!(
            launch_exec_arguments(&name, &spec.executable, &spec.arguments),
            vec![
                "exec".to_owned(),
                name,
                "/usr/bin/desk-clock".to_owned(),
                "/home/kp/Documents/report.pdf".to_owned()
            ]
        );
    }

    #[test]
    fn a_display_without_an_authority_file_still_reaches_the_guest() {
        if !Path::new("/tmp/.X11-unix").exists() {
            return;
        }
        let host = LaunchHost {
            display: Some(":9".to_owned()),
            ..LaunchHost::default()
        };
        let spec = LaunchSpec {
            image_id: profile().verified_test_image_digest.clone(),
            operation_key: "a".repeat(32),
            installation_key: "b".repeat(32),
            home: PathBuf::from("/tmp/private-home"),
            executable: vec!["/usr/bin/desk-clock".to_owned()],
            arguments: Vec::new(),
        };
        let joined = launch_container_arguments(profile(), &spec, &host, "name").join(" ");
        assert!(joined.contains("--env DISPLAY=:9"));
        assert!(joined.contains("--ipc=host"));
        assert!(!joined.contains("XAUTHORITY"));
        assert!(!joined.contains("--shm-size"));
    }

    #[test]
    fn unsafe_executable_and_image_ids_are_rejected() {
        let spec = LaunchSpec {
            image_id: "sha256:short".to_owned(),
            operation_key: "a".repeat(32),
            installation_key: "b".repeat(32),
            home: std::env::temp_dir(),
            executable: vec!["app".to_owned()],
            arguments: Vec::new(),
        };
        assert_eq!(launch(&spec).unwrap_err().code, "image_identity");
        let spec = LaunchSpec {
            image_id: profile().verified_test_image_digest.clone(),
            operation_key: "a".repeat(32),
            installation_key: "b".repeat(32),
            home: std::env::temp_dir(),
            executable: vec!["bad\ncommand".to_owned()],
            arguments: Vec::new(),
        };
        assert_eq!(launch(&spec).unwrap_err().code, "invalid_entry");
    }
}
