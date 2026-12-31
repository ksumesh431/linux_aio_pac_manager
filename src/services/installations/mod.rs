//! AppImage installation lifecycle: plan, apply, observe, launch and safe removal.

use crate::models::Installation;
use crate::services::library::{
    DesktopPaths, Receipt, ReceiptExport, ReceiptIdentity, ReceiptOrigin, generate_key, read_receipt_in,
    receipt_digest, sha256_hex, write_receipt_in,
};
use crate::services::observed::Observed;
use crate::services::operations::{
    Failure, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE, Observation, OperationProvider, Plan,
};
use crate::services::packages::appimage::{self, AppImageError};
use crate::services::update_operation::{UpdateDetails, UpdateObservation, UpdatePlan, UpdateRequest};
use laravel::db;
use laravel::model::create;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

mod accepted_files;
mod apk;
mod deb;
mod flatpak;
mod guest;
mod native;
mod outside;
mod own_files;
mod pacman;
mod portable;
mod portable_update;
mod recipe;
mod rpm;
mod slackware;
mod slots;
mod xbps;

pub use apk::*;
pub use deb::*;
pub use flatpak::*;
use guest::*;
use native::*;
pub use pacman::*;
pub use portable::*;
pub use recipe::*;
pub use rpm::*;
pub use slackware::*;
pub use xbps::*;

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
    /// The package version or Flatpak commit the review showed.
    #[serde(default)]
    pub observed_pin: Option<String>,
    /// Checkboxes the user must tick before this removal can run.
    #[serde(default)]
    pub required_acknowledgements: Vec<String>,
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
    /// `accept` for the acceptance of changed files; none for a plain check.
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub accepted_digest: Option<String>,
    #[serde(default)]
    pub required_acknowledgements: Vec<String>,
}

impl CheckPlan {
    fn accepts_changes(&self) -> bool {
        self.mode.as_deref() == Some(accepted_files::MODE)
    }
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

/// Build the removal review for one installed copy.
pub async fn plan_remove(
    paths: &DesktopPaths,
    _applications: &Path,
    installation_key: &str,
    operation_key: &str,
    expected_revision: i64,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    require_key(installation_key)
        .map_err(|_| PlanFailure::new("invalid_request", "the installation key is invalid"))?;
    if !matches!(mode, "remove" | "missing_entry" | outside::FORGET) {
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
    if mode == outside::FORGET {
        return outside::plan_forget(&installation, operation_key).await;
    }
    if installation.provider == crate::services::packages::guest::PROVIDER {
        return plan_guest_removal(&installation, operation_key, mode).await;
    }
    if installation.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return plan_native_removal(&installation, operation_key, mode).await;
    }
    #[cfg(feature = "flatpak")]
    if installation.provider == FLATPAK_PROVIDER {
        return plan_flatpak_removal(&installation, operation_key, mode).await;
    }
    #[cfg(not(feature = "flatpak"))]
    if installation.provider == FLATPAK_PROVIDER {
        return Err(PlanFailure::new(
            "provider_unavailable",
            "this build does not include the Flatpak provider",
        ));
    }
    own_files::plan_removal(paths, &installation, operation_key, mode).await
}

/// Observe one installed copy and build the read-only check review.
/// Plan the acceptance of an app's changed files.
pub async fn plan_accept(
    paths: &DesktopPaths,
    installation_key: &str,
    expected_revision: i64,
) -> Result<CheckPlan, PlanFailure> {
    let installation = load_installation(installation_key)
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_installation", "the installation does not exist"))?;
    if installation.revision != expected_revision {
        return Err(PlanFailure::new("changed", "the installation changed; reload it"));
    }
    accepted_files::plan(paths, &installation).await
}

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
    if outside::handles(&installation.provider) {
        return outside::plan_check(&installation).await;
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
            mode: None,
            accepted_digest: None,
            required_acknowledgements: Vec::new(),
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
        mode: None,
        accepted_digest: None,
        required_acknowledgements: Vec::new(),
    })
}

fn default_remove_mode() -> String {
    "remove".to_owned()
}

fn export_names(receipt: &Receipt) -> Vec<String> {
    receipt.exports.iter().map(|export| export.name.clone()).collect()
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
                if remove.mode == outside::FORGET {
                    outside::apply_forget(&self.paths, &self.applications, remove).await?;
                    return Ok(Observation::Absent);
                }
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
                own_files::apply_removal(&self.paths, &self.applications, remove).await?;
                Ok(Observation::Absent)
            }
            KIND_CHECK => {
                let check = plan
                    .check
                    .as_ref()
                    .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
                if check.accepts_changes() {
                    return accepted_files::apply(&self.paths, check).await;
                }
                if check.provider == crate::services::packages::guest::PROVIDER {
                    return apply_guest_check(&self.paths, &self.applications, check).await;
                }
                if outside::handles(&check.provider) {
                    return outside::apply_check(&self.paths, check).await;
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
                Some(remove) if remove.mode == outside::FORGET => outside::observe_forget(remove).await,
                Some(remove) if own_files::handles(&remove.provider) => {
                    own_files::observe_removal(&self.paths, remove).await
                }
                Some(remove) => outside::observe_removal(remove).await,
                None => Observation::Unknown,
            },
            KIND_CHECK => match plan.check.as_ref() {
                Some(check) if check.accepts_changes() => accepted_files::observe(check).await,
                _ => Observation::Exact,
            },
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
            if remove.mode == outside::FORGET {
                return outside::complete_removal(&self.paths, &self.applications, remove).await;
            }
            complete_remove(&self.paths, &self.applications, remove).await?;
        } else if let Some(check) = plan.check.as_ref().filter(|check| check.accepts_changes()) {
            accepted_files::settle(&self.paths, check).await?;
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
        }
        if plan.kind == KIND_REMOVE
            && let Some(remove) = plan.removal.as_ref()
        {
            if own_files::handles(&remove.provider) {
                return own_files::restore_removal(remove).await;
            }
            return outside::restore_removal(remove).await;
        }
        if let Some(check) = plan.check.as_ref().filter(|check| check.accepts_changes()) {
            return accepted_files::settle(&self.paths, check).await;
        }
        // Reconcile calls this for an install only after observing that nothing was installed.
        if plan.kind == KIND_INSTALL
            && let Some(installation_key) = plan.installation_key()
        {
            close_reservation(installation_key).await;
        }
        Ok(())
    }

    async fn plan_update(&self, request: &UpdateRequest) -> Result<UpdateDetails, Failure> {
        match request.installation.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::plan(&self.paths, request).await,
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => flatpak::update::plan(request).await,
            _ => Err(not_wired()),
        }
    }

    async fn prepare_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        match plan.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::prepare(&self.paths, plan).await,
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => flatpak::update::prepare(plan).await,
            _ => Err(not_wired()),
        }
    }

    async fn apply_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        match plan.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::apply(&self.paths, plan).await,
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => flatpak::update::apply(plan).await,
            _ => Err(not_wired()),
        }
    }

    async fn observe_update(&self, plan: &UpdatePlan) -> UpdateObservation {
        match plan.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::observe(&self.paths, plan).await,
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => flatpak::update::observe(plan).await,
            _ => UpdateObservation::Unavailable("provider_not_wired"),
        }
    }

    async fn discard_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        match plan.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::discard(&self.paths, plan).await,
            // Flatpak keeps what it downloaded and uses it for the next update.
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => Ok(()),
            _ => Err(not_wired()),
        }
    }

    async fn retire_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        match plan.provider.as_str() {
            PROVIDER | TAR_PROVIDER => portable_update::retire(&self.paths, plan).await,
            #[cfg(feature = "flatpak")]
            FLATPAK_PROVIDER => {
                // Only disk space is at stake, so a failure must not block the updated app.
                // The next update or removal frees it.
                let _ = crate::services::packages::flatpak::free_old_versions();
                Ok(())
            }
            _ => Err(not_wired()),
        }
    }

    fn workspace(&self) -> Option<&Path> {
        Some(&self.paths.data_dir)
    }

    fn applications(&self) -> Option<&Path> {
        Some(&self.applications)
    }
}

/// Formats this build can update.
pub fn can_update(provider: &str) -> bool {
    matches!(provider, PROVIDER | TAR_PROVIDER) || (cfg!(feature = "flatpak") && provider == FLATPAK_PROVIDER)
}

fn not_wired() -> Failure {
    Failure::Known("provider_not_wired".to_owned())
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

async fn complete_remove(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    if plan.provider == crate::services::packages::host::PROVIDER_NATIVE {
        return complete_native_remove(paths, plan).await;
    }
    #[cfg(feature = "flatpak")]
    if plan.provider == FLATPAK_PROVIDER {
        return complete_flatpak_remove(paths, plan).await;
    }
    if plan.provider == crate::services::packages::guest::PROVIDER {
        return outside::complete_removal(paths, applications, plan).await;
    }
    own_files::complete_removal(paths, applications, plan).await
}

async fn close_reservation(installation_key: &str) {
    let _ = db::query!(
        "UPDATE installations SET state = 'removed', removed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await;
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
    _applications: &Path,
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
    Ok(disk_receipt)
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
