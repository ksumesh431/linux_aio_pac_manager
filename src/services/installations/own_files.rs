//! Removing an AppImage or archive app, also when its files changed after install.
//!
//! Original files are deleted. Files that were added are moved to
//! `user-data/<key>/kept-files/`. Original files that were edited are deleted
//! only after the user confirmed the list.

use std::collections::BTreeMap;

use super::outside::{begin_removing, change_lock, keep_file, known, load_row, load_unchanged, mark_removed};
use super::*;
use crate::services::packages::archive::{EntryKind, Inventory, SinceInstall};

/// The review checkbox for deleting original files that were edited.
pub(super) const ACK_CHANGED_FILES: &str = "delete_changed_files";
const LISTED: usize = 10;

/// True for the providers this file handles.
pub(super) fn handles(provider: &str) -> bool {
    matches!(provider, PROVIDER | TAR_PROVIDER)
}

/// How the app folder differs from what was installed. Paths are relative to it.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Changes {
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub missing: Vec<String>,
}

impl Changes {
    pub(super) fn find(app_dir: &Path, receipt: &Receipt) -> std::io::Result<Self> {
        // An unreadable list of originals makes every file "added", so all of them are kept.
        let mut originals: BTreeMap<String, _> = fs::read(app_dir.join("inventory.json"))
            .ok()
            .filter(|bytes| Some(sha256_hex(bytes).as_str()) == receipt.inventory_digest.as_deref())
            .and_then(|bytes| Inventory::parse(&bytes).ok())
            .map(|inventory| inventory.paths)
            .unwrap_or_default()
            .into_iter()
            .map(|entry| {
                let path = entry.path.strip_prefix("payload/").unwrap_or(&entry.path);
                (format!("payload/{path}"), entry)
            })
            .collect();
        let mut found = Self::default();
        let mut folders = vec![PathBuf::new()];
        while let Some(folder) = folders.pop() {
            let entries = match fs::read_dir(app_dir.join(&folder)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                entries => entries?,
            };
            for entry in entries {
                let entry = entry?;
                let path = folder.join(entry.file_name());
                let name = path.to_string_lossy().into_owned();
                let kind = entry.file_type()?;
                if kind.is_file() && is_manager_file(&name) {
                    continue;
                }
                match originals.remove(&name) {
                    _ if kind.is_dir() && name == "payload" => folders.push(path),
                    Some(original) if original.since_install == Some(SinceInstall::Added) => {
                        originals.retain(|path, _| !path.starts_with(&format!("{name}/")));
                        found.added.push(name);
                    }
                    Some(original) if kind.is_dir() && original.kind == EntryKind::Dir => folders.push(path),
                    Some(original) if kind.is_file() && original.kind == EntryKind::File => {
                        let digest =
                            crate::services::library::sha256_file(&entry.path()).map_err(std::io::Error::other)?;
                        if original.since_install.is_some() || original.sha256.as_deref() != Some(digest.as_str()) {
                            found.changed.push(name);
                        }
                    }
                    _ => found.added.push(name),
                }
            }
        }
        found.missing = originals
            .into_iter()
            .filter(|(_, entry)| entry.since_install != Some(SinceInstall::Added))
            .map(|(path, _)| path)
            .collect();
        found.changed.sort();
        found.added.sort();
        Ok(found)
    }

    /// Identifies what the user reviewed, so apply can refuse a different state.
    pub(super) fn digest(&self) -> String {
        sha256_hex(serde_json::to_vec(self).unwrap_or_default())
    }

    fn warnings(&self, installation_key: &str) -> Vec<String> {
        let mut warnings = Vec::new();
        if !self.changed.is_empty() {
            warnings.push(format!(
                "These files were changed after install and will be deleted: {}",
                listed(&self.changed)
            ));
        }
        if !self.added.is_empty() {
            warnings.push(format!(
                "These files were added after install and will be moved to user-data/{installation_key}/kept-files: {}",
                listed(&self.added)
            ));
        }
        warnings
    }
}

fn is_manager_file(name: &str) -> bool {
    matches!(
        name,
        "manifest.json" | "launch.desktop" | "inventory.json" | "icon.png" | super::accepted_files::NEXT_INVENTORY
    ) || (name.starts_with('.') && name.ends_with(".tmp") && !name.contains('/'))
}

pub(super) fn listed(names: &[String]) -> String {
    let shown = names[..names.len().min(LISTED)].join(", ");
    match names.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

pub(super) async fn plan_removal(
    paths: &DesktopPaths,
    installation: &Installation,
    operation_key: &str,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let app_dir = paths.app_dir(&installation.public_key);
    if mode == "missing_entry" && entry_exists(paths, &installation.public_key, &receipt) {
        return Err(PlanFailure::new("not_missing", "the installed copy is present again"));
    }
    let owned_receipt = receipt.clone();
    let changes = blocking_plan(move || {
        Changes::find(&app_dir, &owned_receipt).map_err(|error| PlanFailure::new("storage", error.to_string()))
    })
    .await?;
    let mut warnings = changes.warnings(&installation.public_key);
    let effects = if mode == "missing_entry" {
        warnings.insert(
            0,
            "The application files are already gone. This removes only the manager's record and launcher.".to_owned(),
        );
        vec![
            "Remove the manager's installation record".to_owned(),
            "Remove any remaining owned launcher metadata".to_owned(),
            "Do not run or reinstall the package".to_owned(),
        ]
    } else {
        vec![
            "Remove the manager-owned copy of this app".to_owned(),
            "Remove the desktop menu entry".to_owned(),
            "Keep your original file and application data".to_owned(),
        ]
    };
    Ok(RemovePlan {
        installation_key: installation.public_key.clone(),
        operation_key: operation_key.to_owned(),
        mode: mode.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        version: installation.version.clone(),
        location_label: format!("apps/{}/", installation.public_key),
        retained_data_label: "Application data is kept on removal".to_owned(),
        exports: export_names(&receipt),
        observed_pin: Some(changes.digest()),
        required_acknowledgements: if changes.changed.is_empty() {
            Vec::new()
        } else {
            vec![ACK_CHANGED_FILES.to_owned()]
        },
        effects,
        warnings,
    })
}

fn entry_exists(paths: &DesktopPaths, installation_key: &str, receipt: &Receipt) -> bool {
    match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => {
            paths.app_dir(installation_key).join(entry).exists()
        }
        _ => true,
    }
}

pub(super) async fn apply_removal(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    crate::services::library::ensure_private_dir(&paths.retired).map_err(|error| known(format!("storage:{error}")))?;
    let _lock = change_lock(paths, &plan.installation_key)?;
    let installation = load_unchanged(&plan.installation_key, plan.revision).await?;
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| known("invalid_receipt"))?;
    if plan.mode == "missing_entry" && entry_exists(paths, &plan.installation_key, &receipt) {
        return Err(known("not_missing"));
    }
    let app_dir = paths.app_dir(&plan.installation_key);
    let changes = Changes::find(&app_dir, &receipt).map_err(|error| known(format!("storage:{error}")))?;
    let unreviewed = match plan.observed_pin.as_deref() {
        Some(reviewed) => reviewed != changes.digest(),
        // A plan from before this check existed never listed changed files.
        None => !changes.changed.is_empty(),
    };
    if unreviewed {
        return Err(known("changed"));
    }
    begin_removing(&installation).await?;
    if app_dir.exists()
        && let Err(error) = rename_no_replace(&app_dir, &paths.retired.join(&plan.operation_key))
    {
        super::outside::undo_removing(&installation).await;
        return Err(known(format!("withdraw:{error}")));
    }
    finish(paths, applications, plan, &receipt).await
}

/// Runs after the app folder was moved to `retired`. Every step can run again after a stop.
async fn finish(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &RemovePlan,
    receipt: &Receipt,
) -> Result<(), Failure> {
    let unfinished = |error: std::io::Error| Failure::Unknown(format!("cleanup:{error}"));
    let retired = paths.retired.join(&plan.operation_key);
    if retired.exists() {
        for name in Changes::find(&retired, receipt).map_err(unfinished)?.added {
            keep_file(paths, &plan.installation_key, &retired.join(name)).map_err(unfinished)?;
        }
        fs::remove_dir_all(&retired).map_err(unfinished)?;
    }
    super::outside::withdraw_exports(paths, applications, &plan.installation_key, receipt).map_err(unfinished)?;
    mark_removed(&plan.installation_key).await
}

pub(super) async fn complete_removal(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &RemovePlan,
) -> Result<(), Failure> {
    let installation = load_row(&plan.installation_key).await?;
    match installation.state.as_str() {
        "removed" => return Ok(()),
        "removing" => {}
        _ => return Err(known("not_removing")),
    }
    if paths.app_dir(&plan.installation_key).exists() {
        return Err(known("absence_unproven"));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| known("invalid_receipt"))?;
    finish(paths, applications, plan, &receipt).await
}

/// `Exact`: the app folder is still in place, so the row can be put back.
/// `Absent`: the folder was withdrawn, so the removal can finish.
pub(super) async fn observe_removal(paths: &DesktopPaths, plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    match installation.state.as_str() {
        "removed" => Observation::Absent,
        "removing" if !paths.app_dir(&plan.installation_key).exists() => Observation::Absent,
        // Nothing was withdrawn yet, or the removal never started.
        _ => Observation::Exact,
    }
}

pub(super) async fn restore_removal(plan: &RemovePlan) -> Result<(), Failure> {
    let installation_key = plan.installation_key.clone();
    db::query!(
        "UPDATE installations SET state = 'installed', revision = revision + 1, problem_code = 'interrupted_removal',
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    Ok(())
}
