//! Flatpak user-scope adapter backed by the system libflatpak binding.
//!
//! Only compiled with the `flatpak` feature. The default build reports the
//! provider as unavailable because the native dependency is not linked.

use std::cell::RefCell;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use libflatpak::prelude::*;
use serde::{Deserialize, Serialize};

pub const PROVIDER: &str = "flatpak";
pub const PROFILE: &str = "flatpak-user";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatpakError {
    pub code: &'static str,
    pub message: String,
}

impl FlatpakError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FlatpakRef {
    pub name: String,
    pub arch: String,
    pub branch: String,
    pub runtime: bool,
}

impl FlatpakRef {
    #[must_use]
    pub fn format(&self) -> String {
        format!(
            "{}/{}/{}/{}",
            if self.runtime { "runtime" } else { "app" },
            self.name,
            self.arch,
            self.branch
        )
    }

    pub fn parse(value: &str) -> Result<Self, FlatpakError> {
        let mut parts = value.split('/');
        let kind = parts.next().unwrap_or_default();
        let name = parts.next().unwrap_or_default();
        let arch = parts.next().unwrap_or_default();
        let branch = parts.next().unwrap_or_default();
        if parts.next().is_some()
            || !matches!(kind, "app" | "runtime")
            || name.is_empty()
            || arch.is_empty()
            || branch.is_empty()
            || name.len() > 255
            || arch.len() > 32
            || branch.len() > 128
            || value.chars().any(char::is_control)
        {
            return Err(FlatpakError::new("invalid_ref", "the Flatpak reference is invalid"));
        }
        Ok(Self {
            name: name.to_owned(),
            arch: arch.to_owned(),
            branch: branch.to_owned(),
            runtime: kind == "runtime",
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakCapability {
    pub provider: &'static str,
    pub profile: &'static str,
    pub available: bool,
    pub reason_code: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakInstallation {
    pub reference: String,
    pub commit: String,
    pub origin: String,
}

#[must_use]
pub fn capability() -> FlatpakCapability {
    match user_installation() {
        Ok(_) => FlatpakCapability {
            provider: PROVIDER,
            profile: PROFILE,
            available: true,
            reason_code: None,
        },
        Err(error) => FlatpakCapability {
            provider: PROVIDER,
            profile: PROFILE,
            available: false,
            reason_code: Some(error.code),
        },
    }
}

fn user_installation() -> Result<libflatpak::Installation, FlatpakError> {
    libflatpak::Installation::new_user(Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("provider_unavailable", error.to_string()))
}

/// libflatpak lists nothing when it may not read its folders, which would look
/// like a removed app. A folder that does not exist is fine.
fn require_readable(folder: &std::path::Path) -> Result<(), FlatpakError> {
    match std::fs::read_dir(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(FlatpakError::new(
            "provider_unavailable",
            format!("the Flatpak folder cannot be read: {error}"),
        )),
        _ => Ok(()),
    }
}

/// All refs currently installed in the user installation.
pub fn installed_refs() -> Result<Vec<FlatpakInstallation>, FlatpakError> {
    let installation = user_installation()?;
    let refs = installation
        .list_installed_refs(Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("observe_failed", error.to_string()))?;
    Ok(refs
        .into_iter()
        .filter_map(|installed| {
            Some(FlatpakInstallation {
                reference: installed.format_ref()?.to_string(),
                commit: installed.commit()?.to_string(),
                origin: installed.origin()?.to_string(),
            })
        })
        .collect())
}

/// All app refs currently installed in the user installation.
pub fn installed_apps() -> Result<Vec<FlatpakInstallation>, FlatpakError> {
    let installation = user_installation()?;
    let refs = installation
        .list_installed_refs(Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("observe_failed", error.to_string()))?;
    Ok(refs
        .into_iter()
        .filter(|installed| installed.kind() == libflatpak::RefKind::App)
        .filter_map(|installed| {
            Some(FlatpakInstallation {
                reference: installed.format_ref()?.to_string(),
                commit: installed.commit()?.to_string(),
                origin: installed.origin()?.to_string(),
            })
        })
        .collect())
}

pub fn observe_any(reference: &str) -> Result<Option<FlatpakInstallation>, FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    Ok(installed_refs()?
        .into_iter()
        .find(|installed| installed.reference == wanted.format()))
}

pub fn observe(reference: &str) -> Result<Option<FlatpakInstallation>, FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    if let Some(root) = user_installation()?.path().and_then(|folder| folder.path()) {
        let mut folder = root.join("app");
        require_readable(&root)?;
        require_readable(&folder)?;
        for part in [&wanted.name, &wanted.arch, &wanted.branch] {
            folder.push(part);
            require_readable(&folder)?;
        }
    }
    Ok(installed_apps()?
        .into_iter()
        .find(|installed| installed.reference == wanted.format()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakRemote {
    pub name: String,
    pub url: String,
    pub disabled: bool,
    pub gpg_verify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakOffer {
    pub remote: String,
    pub reference: String,
    pub name: String,
    pub arch: String,
    pub branch: String,
    pub commit: String,
    pub download_size: u64,
    pub installed_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakBundle {
    pub reference: String,
    pub name: String,
    pub arch: String,
    pub branch: String,
    pub commit: String,
    pub origin: Option<String>,
    pub installed_size: u64,
    pub runtime_repo_url: Option<String>,
}

#[must_use]
pub fn remote_name_for_url(url: &str) -> String {
    let parsed = url::Url::parse(url).ok();
    let host = parsed
        .as_ref()
        .and_then(url::Url::host_str)
        .unwrap_or("flatpak")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .take(48)
        .collect::<String>();
    let digest = crate::services::library::sha256_hex(url.as_bytes());
    format!("aio-{host}-{}", &digest[..12])
}

pub fn list_remotes() -> Result<Vec<FlatpakRemote>, FlatpakError> {
    let installation = user_installation()?;
    let remotes = installation
        .list_remotes(Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("observe_failed", error.to_string()))?;
    Ok(remotes
        .into_iter()
        .filter_map(|remote| {
            Some(FlatpakRemote {
                name: remote.name()?.to_string(),
                url: remote.url()?.to_string(),
                disabled: remote.is_disabled(),
                gpg_verify: remote.is_gpg_verify(),
            })
        })
        .collect())
}

pub fn find_remote(name: &str) -> Result<Option<FlatpakRemote>, FlatpakError> {
    Ok(list_remotes()?.into_iter().find(|remote| remote.name == name))
}

/// Add a reviewed user remote. Flatpak verifies its key material when the
/// remote is used; this function only stores the reviewed endpoint.
pub fn add_remote(name: &str, url: &str, gpg_key_base64: Option<&str>) -> Result<(), FlatpakError> {
    if name.is_empty() || name.len() > 255 || name.chars().any(char::is_control) {
        return Err(FlatpakError::new("invalid_remote", "the remote name is invalid"));
    }
    let parsed = url::Url::parse(url).map_err(|_| FlatpakError::new("invalid_url", "the remote URL is invalid"))?;
    if !matches!(parsed.scheme(), "https" | "file") {
        return Err(FlatpakError::new("invalid_url", "the remote URL must be HTTPS"));
    }
    let installation = user_installation()?;
    let remote = libflatpak::Remote::new(name);
    remote.set_url(url);
    remote.set_gpg_verify(true);
    if let Some(key) = gpg_key_base64.filter(|key| !key.trim().is_empty()) {
        let bytes = STANDARD
            .decode(key.trim())
            .map_err(|_| FlatpakError::new("invalid_key", "the remote signing key is not valid base64"))?;
        if bytes.is_empty() || bytes.len() > 1024 * 1024 {
            return Err(FlatpakError::new(
                "invalid_key",
                "the remote signing key is not bounded",
            ));
        }
        remote.set_gpg_key(&libflatpak::glib::Bytes::from_owned(bytes));
    }
    installation
        .add_remote(&remote, false, Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("remote_add_failed", error.to_string()))
}

pub fn remove_remote(name: &str) -> Result<(), FlatpakError> {
    let installation = user_installation()?;
    installation
        .remove_remote(name, Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("remote_remove_failed", error.to_string()))
}

/// Typed application offers currently visible in one configured user remote.
/// Runtime-only entries are excluded from discovery.
pub fn remote_offers(remote: &str) -> Result<Vec<FlatpakOffer>, FlatpakError> {
    let installation = user_installation()?;
    let refs = installation
        .list_remote_refs_sync(remote, Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("remote_unreachable", error.to_string()))?;
    let arch = libflatpak::default_arch()
        .map(|arch| arch.to_string())
        .unwrap_or_default();
    Ok(refs
        .into_iter()
        .filter(|reference| reference.kind() == libflatpak::RefKind::App)
        .filter(|reference| reference.arch().as_deref() == Some(arch.as_str()))
        .filter_map(|reference| {
            Some(FlatpakOffer {
                remote: reference.remote_name()?.to_string(),
                reference: reference.format_ref()?.to_string(),
                name: reference.name()?.to_string(),
                arch: reference.arch()?.to_string(),
                branch: reference.branch()?.to_string(),
                commit: reference.commit()?.to_string(),
                download_size: reference.download_size(),
                installed_size: reference.installed_size(),
            })
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedOperation {
    pub reference: String,
    pub remote: Option<String>,
    pub runtime: bool,
    pub commit: String,
    pub download_size: u64,
    pub installed_size: u64,
}

/// Resolve an install without deploying it, returning the exact operation set
/// Flatpak chose (the application plus any runtime/extension commitments).
pub fn resolve_install(remote: &str, reference: &str) -> Result<Vec<ResolvedOperation>, FlatpakError> {
    let installation = user_installation()?;
    let transaction =
        libflatpak::Transaction::for_installation(&installation, Option::<&libflatpak::gio::Cancellable>::None)
            .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction.set_no_deploy(true);
    transaction.set_disable_prune(true);
    transaction
        .add_install(remote, reference, &[])
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    let captured = Rc::new(RefCell::new(Vec::new()));
    let sink = captured.clone();
    transaction.connect_ready(move |transaction| {
        *sink.borrow_mut() = transaction.operations();
        false
    });
    let _ = transaction.run(Option::<&libflatpak::gio::Cancellable>::None);
    let operations = captured.borrow().clone();
    let resolved = operations
        .into_iter()
        .filter_map(|operation| {
            let reference = libflatpak::Ref::parse(&operation.get_ref()?).ok()?;
            Some(ResolvedOperation {
                reference: reference.format_ref()?.to_string(),
                remote: operation.remote().map(|remote| remote.to_string()),
                runtime: reference.kind() == libflatpak::RefKind::Runtime,
                commit: operation.commit().map(|commit| commit.to_string()).unwrap_or_default(),
                download_size: operation.download_size(),
                installed_size: operation.installed_size(),
            })
        })
        .collect::<Vec<_>>();
    if resolved.is_empty() {
        return Err(FlatpakError::new(
            "resolution_failed",
            "Flatpak did not return a resolved operation set",
        ));
    }
    Ok(resolved)
}

fn validate_resolved(operations: &[ResolvedOperation], remote: &str, reference: &str) -> Result<(), FlatpakError> {
    if !operations
        .iter()
        .any(|operation| operation.reference == reference && !operation.runtime)
    {
        return Err(FlatpakError::new(
            "resolution_changed",
            "the resolved transaction no longer installs the reviewed app ref",
        ));
    }
    if operations
        .iter()
        .any(|operation| operation.remote.as_deref() != Some(remote))
    {
        return Err(FlatpakError::new(
            "unexpected_remote",
            "the resolved transaction uses a remote outside the reviewed set",
        ));
    }
    Ok(())
}

fn resolved_operations(transaction: &libflatpak::Transaction) -> Vec<ResolvedOperation> {
    transaction
        .operations()
        .iter()
        .filter_map(|operation| {
            let reference = libflatpak::Ref::parse(&operation.get_ref()?).ok()?;
            Some(ResolvedOperation {
                reference: reference.format_ref()?.to_string(),
                remote: operation.remote().map(|remote| remote.to_string()),
                runtime: reference.kind() == libflatpak::RefKind::Runtime,
                commit: operation.commit().map(|commit| commit.to_string()).unwrap_or_default(),
                download_size: operation.download_size(),
                installed_size: operation.installed_size(),
            })
        })
        .collect()
}

/// Install one exact app ref from an already configured user remote.
pub fn install_from_remote(remote: &str, reference: &str) -> Result<FlatpakInstallation, FlatpakError> {
    if remote.is_empty() || remote.len() > 255 || remote.chars().any(char::is_control) {
        return Err(FlatpakError::new("invalid_remote", "the remote name is invalid"));
    }
    let wanted = FlatpakRef::parse(reference)?;
    if wanted.runtime {
        return Err(FlatpakError::new("invalid_ref", "only app refs can be installed"));
    }
    if observe(reference)?.is_some() {
        return Err(FlatpakError::new(
            "already_installed",
            "this user app ref is already installed",
        ));
    }
    let installation = user_installation()?;
    let transaction =
        libflatpak::Transaction::for_installation(&installation, Option::<&libflatpak::gio::Cancellable>::None)
            .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction.set_disable_prune(true);
    transaction
        .add_install(remote, &wanted.format(), &[])
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    let approved_remote = remote.to_owned();
    let approved_reference = wanted.format();
    let rejected = Rc::new(RefCell::new(None::<FlatpakError>));
    let sink = rejected.clone();
    let checked_reference = approved_reference.clone();
    transaction.connect_ready(move |transaction| {
        let resolved = resolved_operations(transaction);
        match validate_resolved(&resolved, &approved_remote, &checked_reference) {
            Ok(()) => true,
            Err(error) => {
                *sink.borrow_mut() = Some(error);
                false
            }
        }
    });
    let outcome = transaction.run(Option::<&libflatpak::gio::Cancellable>::None);
    if let Some(error) = rejected.borrow_mut().take() {
        return Err(error);
    }
    outcome.map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    observe(reference)?.ok_or_else(|| FlatpakError::new("not_observed", "the app ref was not observed after install"))
}

/// Inspect a local `.flatpak` bundle without importing it or starting a transaction.
pub fn inspect_bundle(path: &std::path::Path) -> Result<FlatpakBundle, FlatpakError> {
    let file = libflatpak::gio::File::for_path(path);
    let bundle =
        libflatpak::BundleRef::new(&file).map_err(|error| FlatpakError::new("invalid_bundle", error.to_string()))?;
    let reference = bundle
        .format_ref()
        .ok_or_else(|| FlatpakError::new("invalid_bundle", "the bundle has no reference"))?
        .to_string();
    Ok(FlatpakBundle {
        reference,
        name: bundle.name().map(|name| name.to_string()).unwrap_or_default(),
        arch: bundle.arch().map(|arch| arch.to_string()).unwrap_or_default(),
        branch: bundle.branch().map(|branch| branch.to_string()).unwrap_or_default(),
        commit: bundle.commit().map(|commit| commit.to_string()).unwrap_or_default(),
        origin: bundle.origin().map(|origin| origin.to_string()),
        installed_size: bundle.installed_size(),
        runtime_repo_url: bundle.runtime_repo_url().map(|url| url.to_string()),
    })
}

/// Install one reviewed local bundle. Signatures are verified by Flatpak's
/// normal transaction path; no remote is added during this call.
pub fn install_bundle(path: &std::path::Path) -> Result<FlatpakInstallation, FlatpakError> {
    let inspected = inspect_bundle(path)?;
    let parsed = FlatpakRef::parse(&inspected.reference)?;
    if parsed.runtime {
        return Err(FlatpakError::new("invalid_ref", "only app bundles can be installed"));
    }
    if observe(&inspected.reference)?.is_some() {
        return Err(FlatpakError::new(
            "already_installed",
            "this user app ref is already installed",
        ));
    }
    let installation = user_installation()?;
    let transaction =
        libflatpak::Transaction::for_installation(&installation, Option::<&libflatpak::gio::Cancellable>::None)
            .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction.set_disable_prune(true);
    let file = libflatpak::gio::File::for_path(path);
    transaction
        .add_install_bundle(&file, None)
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction
        .run(Option::<&libflatpak::gio::Cancellable>::None)
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    observe(&inspected.reference)?
        .ok_or_else(|| FlatpakError::new("not_observed", "the app ref was not observed after install"))
}

/// Whether a running instance of this exact user ref exists.
pub fn running(reference: &str) -> Result<bool, FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    Ok(libflatpak::Instance::all().iter().any(|instance| {
        instance.is_running()
            && instance.app().as_deref() == Some(wanted.name.as_str())
            && instance.arch().as_deref() == Some(wanted.arch.as_str())
            && instance.branch().as_deref() == Some(wanted.branch.as_str())
    }))
}

/// Whether removing `app` may also remove `reference`: the app itself, or an
/// extension that belongs to it, such as `<app id>.Locale` with its translations.
fn removed_with(app: &FlatpakRef, reference: &str) -> bool {
    FlatpakRef::parse(reference).is_ok_and(|other| {
        other == *app
            || (other.runtime
                && other.arch == app.arch
                && other
                    .name
                    .strip_prefix(&app.name)
                    .is_some_and(|rest| rest.starts_with('.')))
    })
}

/// Remove the exact user app ref and its own extensions; runtimes and other refs are untouched.
pub fn remove(reference: &str) -> Result<(), FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    if wanted.runtime {
        return Err(FlatpakError::new("invalid_ref", "only app refs can be removed"));
    }
    if observe(reference)?.is_none() {
        return Err(FlatpakError::new("not_installed", "this user app ref is not installed"));
    }
    if running(reference)? {
        return Err(FlatpakError::new(
            "in_use",
            "this Flatpak application is running; close it before removing",
        ));
    }
    let installation = user_installation()?;
    let transaction =
        libflatpak::Transaction::for_installation(&installation, Option::<&libflatpak::gio::Cancellable>::None)
            .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction.set_disable_prune(true);
    transaction
        .add_uninstall(&wanted.format())
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    let approved = wanted.clone();
    let rejected = Rc::new(RefCell::new(false));
    let sink = rejected.clone();
    transaction.connect_ready(move |transaction| {
        let unexpected = transaction.operations().iter().any(|operation| {
            operation.operation_type() != libflatpak::TransactionOperationType::Uninstall
                || !operation
                    .get_ref()
                    .is_some_and(|reference| removed_with(&approved, &reference))
        });
        if let Ok(mut rejected) = sink.try_borrow_mut() {
            *rejected = unexpected;
        }
        !unexpected
    });
    let outcome = transaction.run(Option::<&libflatpak::gio::Cancellable>::None);
    if *rejected.borrow() {
        return Err(FlatpakError::new(
            "unexpected_operation",
            "the removal transaction included something other than this app and its own extensions",
        ));
    }
    outcome.map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    if observe(reference)?.is_some() {
        return Err(FlatpakError::new("remove_failed", "the app ref is still installed"));
    }
    Ok(())
}

/// Launch the exact user app ref through the documented user-scoped command.
pub fn launch(reference: &str) -> Result<Child, FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    if wanted.runtime {
        return Err(FlatpakError::new("invalid_ref", "only app refs can be launched"));
    }
    if observe(reference)?.is_none() {
        return Err(FlatpakError::new("not_installed", "this user app ref is not installed"));
    }
    Command::new("flatpak")
        .args(["--user", "run", &wanted.format()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| FlatpakError::new("launch_failed", error.to_string()))
}

/// Parse a bounded `.flatpakref` document; the returned fields still require a
/// source/remote review before use.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakRefFile {
    pub name: String,
    pub branch: String,
    pub url: String,
    pub gpg_key: Option<String>,
    pub runtime_repo: Option<String>,
}

pub fn parse_flatpakref(bytes: &[u8]) -> Result<FlatpakRefFile, FlatpakError> {
    if bytes.len() > 64 * 1024 {
        return Err(FlatpakError::new("too_large", "the .flatpakref file is too large"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| FlatpakError::new("invalid_ref", "invalid UTF-8"))?;
    let mut name = None;
    let mut branch = None;
    let mut url = None;
    let mut gpg_key = None;
    let mut runtime_repo = None;
    let mut in_ref = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_ref = line == "[Flatpak Ref]";
            continue;
        }
        if !in_ref {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Name" => name = Some(value.to_owned()),
            "Branch" => branch = Some(value.to_owned()),
            "Url" => url = Some(value.to_owned()),
            "GPGKey" => gpg_key = Some(value.to_owned()),
            "RuntimeRepo" => runtime_repo = Some(value.to_owned()),
            _ => {}
        }
    }
    let name = name.ok_or_else(|| FlatpakError::new("invalid_ref", "the .flatpakref has no Name"))?;
    let branch = branch.ok_or_else(|| FlatpakError::new("invalid_ref", "the .flatpakref has no Branch"))?;
    let url = url.ok_or_else(|| FlatpakError::new("invalid_ref", "the .flatpakref has no Url"))?;
    let parsed = url::Url::parse(&url).map_err(|_| FlatpakError::new("invalid_url", "the URL is invalid"))?;
    if !matches!(parsed.scheme(), "https" | "file") {
        return Err(FlatpakError::new("invalid_url", "the URL must be HTTPS"));
    }
    FlatpakRef::parse(&format!("app/{name}/x86_64/{branch}"))?;
    Ok(FlatpakRefFile {
        name,
        branch,
        url,
        gpg_key,
        runtime_repo,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakRepoFile {
    pub url: String,
    pub gpg_key: Option<String>,
    pub title: Option<String>,
    pub comment: Option<String>,
    pub default_branch: Option<String>,
    pub runtime_repo: Option<String>,
}

/// Parse a bounded `.flatpakrepo` key file. The result is a source review, not
/// an installable application.
pub fn parse_flatpakrepo(bytes: &[u8]) -> Result<FlatpakRepoFile, FlatpakError> {
    if bytes.len() > 64 * 1024 {
        return Err(FlatpakError::new("too_large", "the .flatpakrepo file is too large"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| FlatpakError::new("invalid_repo", "invalid UTF-8"))?;
    let mut url = None;
    let mut gpg_key = None;
    let mut title = None;
    let mut comment = None;
    let mut default_branch = None;
    let mut runtime_repo = None;
    let mut in_repo = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_repo = line == "[Flatpak Repo]";
            continue;
        }
        if !in_repo {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Url" => url = Some(value.to_owned()),
            "GPGKey" => gpg_key = Some(value.to_owned()),
            "Title" => title = Some(value.to_owned()),
            "Comment" => comment = Some(value.to_owned()),
            "DefaultBranch" => default_branch = Some(value.to_owned()),
            "RuntimeRepo" => runtime_repo = Some(value.to_owned()),
            _ => {}
        }
    }
    let url = url.ok_or_else(|| FlatpakError::new("invalid_repo", "the .flatpakrepo has no Url"))?;
    let parsed = url::Url::parse(&url).map_err(|_| FlatpakError::new("invalid_url", "the URL is invalid"))?;
    if !matches!(parsed.scheme(), "https" | "file") {
        return Err(FlatpakError::new("invalid_url", "the repository URL must be HTTPS"));
    }
    Ok(FlatpakRepoFile {
        url,
        gpg_key,
        title,
        comment,
        default_branch,
        runtime_repo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_covers_only_the_app_and_its_own_extensions() {
        let app = FlatpakRef::parse("app/org.example.Clock/x86_64/master").unwrap();
        for (reference, expected) in [
            ("app/org.example.Clock/x86_64/master", true),
            ("runtime/org.example.Clock.Locale/x86_64/master", true),
            ("runtime/org.example.Clock.Plugin.Moon/x86_64/2", true),
            ("app/org.example.Clock/x86_64/beta", false),
            ("app/org.example.Clock.Extra/x86_64/master", false),
            ("runtime/org.example.ClockTools.Locale/x86_64/master", false),
            ("runtime/org.example.Clock.Locale/aarch64/master", false),
            ("runtime/org.example.Platform/x86_64/master", false),
        ] {
            assert_eq!(removed_with(&app, reference), expected, "{reference}");
        }
    }

    #[test]
    fn refs_and_ref_files_are_bounded() {
        let reference = FlatpakRef::parse("app/org.example.Clock/x86_64/master").unwrap();
        assert_eq!(reference.format(), "app/org.example.Clock/x86_64/master");
        assert!(FlatpakRef::parse("app/../x86_64/master").is_err());
        assert!(FlatpakRef::parse("app/org.example.Clock/x86_64/master/extra").is_err());
        let ref_file = b"[Flatpak Ref]\nName=org.example.Clock\nBranch=master\nUrl=https://example.com/repo/\n";
        assert_eq!(parse_flatpakref(ref_file).unwrap().name, "org.example.Clock");
        assert!(parse_flatpakref(b"[Flatpak Ref]\nName=org.example.Clock\nUrl=https://example.com/\n").is_err());
    }
}
