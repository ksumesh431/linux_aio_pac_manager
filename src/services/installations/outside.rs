//! Host packages and Flatpaks that another tool updated or removed.
//!
//! These apps belong to a package manager the user can also run directly. A new
//! version is accepted by Check. A missing or different app can only be
//! forgotten: its record goes, and no package manager runs.

use super::*;
use crate::services::library::{Locator, app_lock, receipt_bytes, replace_receipt_in};
use crate::services::observed::{self, RECORD_ONLY};
use crate::services::packages::host;

pub(super) const FORGET: &str = "forget";
const DAMAGED_RECORD: &str = "invalid_receipt";

/// True for the providers this file handles.
pub(super) fn handles(provider: &str) -> bool {
    provider == host::PROVIDER_NATIVE || (cfg!(feature = "flatpak") && provider == FLATPAK_PROVIDER)
}

/// Ask the app's own package manager about it. Changes nothing.
pub(super) async fn observe_record(receipt: &Receipt) -> Observed {
    let recorded = &receipt.locator;
    match recorded {
        Locator::Native { package, .. } => {
            let Some(manager) = host::detect() else {
                return Observed::Unavailable("host_manager_unavailable");
            };
            if manager.id() != recorded_manager(recorded) {
                return Observed::Different("different_manager");
            }
            let found = host::query(&manager, package).await;
            observed::host(recorded, &manager, found)
        }
        #[cfg(feature = "flatpak")]
        Locator::Flatpak { reference, .. } => {
            let found = crate::services::packages::flatpak::observe(reference)
                .map(|found| found.map(|found| (found.origin, found.commit)))
                .map_err(|error| error.code);
            observed::flatpak(recorded, found)
        }
        Locator::Guest { image_id, .. } => guest_image(receipt, image_id).await,
        _ => Observed::Unavailable("provider_unavailable"),
    }
}

/// A guest app is its own container image, so it is either the recorded one or gone.
async fn guest_image(receipt: &Receipt, image_id: &str) -> Observed {
    use crate::services::packages::guest;
    match guest::image_present(image_id).await {
        Ok(true) => {}
        Ok(false) => return Observed::Absent("missing_image"),
        Err(error) => return Observed::Unavailable(error.code),
    }
    let owner = guest::owner_labels(&receipt.operation_key, &receipt.installation_key, "installed");
    match guest::verify_image(image_id, image_id, &owner).await {
        Ok(_) => Observed::Exact,
        Err(error) if error.code == "image_identity" => Observed::Different("different_image"),
        Err(error) => Observed::Unavailable(error.code),
    }
}

fn recorded_manager(recorded: &Locator) -> &str {
    match recorded {
        Locator::Native { manager, .. } => manager,
        _ => "",
    }
}

/// The locator to record for what is installed now.
async fn current_locator(recorded: &Locator, seen: &Observed) -> Result<Locator, &'static str> {
    match recorded {
        Locator::Native {
            manager,
            package,
            version,
            arch,
            executable,
            ..
        } => {
            let entry_present = executable.first().is_some_and(|path| host::host_path(path).exists());
            if *seen == Observed::Exact && entry_present {
                return Ok(recorded.clone());
            }
            let host_manager = host::detect().ok_or("host_manager_unavailable")?;
            let entry = host::discover_entry(&host_manager, package)
                .await
                .map_err(|error| error.code)?;
            let version = match seen {
                Observed::Updated(found) => found.clone(),
                _ => version.clone(),
            };
            Ok(Locator::Native {
                manager: manager.clone(),
                package: package.clone(),
                version,
                arch: arch.clone(),
                entry_id: native_entry_id(&entry.entry_id),
                executable: entry.executable,
            })
        }
        Locator::Flatpak {
            scope,
            reference,
            origin,
            commit,
        } => {
            let commit = match seen {
                Observed::Updated(found) => found.clone(),
                _ => commit.clone(),
            };
            Ok(Locator::Flatpak {
                scope: scope.clone(),
                reference: reference.clone(),
                origin: origin.clone(),
                commit,
            })
        }
        _ => Err("invalid_locator"),
    }
}

pub(super) fn native_entry_id(entry_id: &str) -> String {
    sha256_hex(entry_id.as_bytes())[..32].to_owned()
}

fn version_of(locator: &Locator) -> String {
    match locator {
        Locator::Native { version, .. } => version.clone(),
        Locator::Flatpak { commit, .. } => flatpak_version(commit),
        _ => String::new(),
    }
}

pub(super) async fn plan_check(installation: &Installation) -> Result<CheckPlan, PlanFailure> {
    let Some(receipt) = parse_stored_receipt(installation) else {
        return Ok(damaged_record(installation));
    };
    let seen = observe_record(&receipt).await;
    let (status, problem_code, effect, warning) = match &seen {
        Observed::Exact | Observed::Updated(_) => match current_locator(&receipt.locator, &seen).await {
            Err(code) => (
                "needs_repair",
                Some(code),
                "Record the problem; no packages change.",
                Some("This package is installed but has no app to open.".to_owned()),
            ),
            Ok(locator) if locator == receipt.locator => {
                ("exact", None, "Record a fresh check; no packages change.", None)
            }
            Ok(locator) => (
                "updated",
                None,
                "Record the version that is installed now; no packages change.",
                Some(format!(
                    "Changed outside AIO PAC Manager: {} → {}",
                    version_of(&receipt.locator),
                    version_of(&locator)
                )),
            ),
        },
        Observed::Absent(code) => (
            "absent",
            Some(*code),
            "Record that the app is gone; no packages change.",
            Some("This app was removed outside AIO PAC Manager. You can remove its record next.".to_owned()),
        ),
        Observed::Different(code) => (
            "different",
            Some(*code),
            "Record the problem; no packages change.",
            Some("A different app is installed under this name. You can remove the old record next.".to_owned()),
        ),
        Observed::Unavailable(code) => (
            "unavailable",
            Some(*code),
            "Keep the last known state.",
            Some("The package manager for this app did not answer. Try again later.".to_owned()),
        ),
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
        effects: vec![effect.to_owned()],
        warnings: warning.into_iter().collect(),
        mode: None,
        accepted_digest: None,
        required_acknowledgements: Vec::new(),
    })
}

/// The check result when the stored receipt cannot be read. The record can then only be removed.
pub(super) fn damaged_record(installation: &Installation) -> CheckPlan {
    CheckPlan {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        status: "needs_repair".to_owned(),
        problem_code: Some(DAMAGED_RECORD.to_owned()),
        missing_exports: Vec::new(),
        effects: vec!["Record the problem; nothing else changes.".to_owned()],
        warnings: vec!["The manager's record of this app is damaged. You can remove the record next.".to_owned()],
        mode: None,
        accepted_digest: None,
        required_acknowledgements: Vec::new(),
    }
}

pub(super) async fn apply_check(paths: &DesktopPaths, plan: &CheckPlan) -> Result<Observation, Failure> {
    let installation = load_unchanged(&plan.installation_key, plan.revision).await?;
    let Some(receipt) = parse_stored_receipt(&installation) else {
        mark_problem(&installation, DAMAGED_RECORD).await?;
        return Ok(Observation::Different);
    };
    match observe_record(&receipt).await {
        Observed::Absent(code) => mark_problem(&installation, code).await.map(|()| Observation::Absent),
        Observed::Different(code) => mark_problem(&installation, code).await.map(|()| Observation::Different),
        Observed::Unavailable(_) => Ok(Observation::Unknown),
        seen => match current_locator(&receipt.locator, &seen).await {
            Ok(locator) => save_record(paths, &installation, receipt, locator)
                .await
                .map(|()| Observation::Exact),
            Err(code) => mark_problem(&installation, code).await.map(|()| Observation::Different),
        },
    }
}

/// Write the receipt file first and the database second. If the manager stops
/// between the two, the next Check computes the same receipt and finishes.
async fn save_record(
    paths: &DesktopPaths,
    installation: &Installation,
    mut receipt: Receipt,
    locator: Locator,
) -> Result<(), Failure> {
    let mut version = installation.version.clone();
    if locator != receipt.locator {
        receipt.generation += 1;
        if let Locator::Native { version: found, .. } = &locator {
            version.clone_from(found);
            receipt.identity.version.clone_from(found);
        }
        if let Locator::Flatpak { commit, .. } = &locator {
            version = flatpak_version(commit);
            receipt.identity.version.clone_from(&version);
        }
        receipt.locator = locator;
    }
    let bytes = receipt_bytes(&receipt).map_err(|error| known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let app_dir = paths.app_dir(&installation.public_key);
    let on_disk = read_receipt_in(&app_dir).ok().map(|(bytes, _)| sha256_hex(&bytes));
    if on_disk.as_deref() != Some(digest.as_str()) {
        let _lock = change_lock(paths, &installation.public_key)?;
        replace_receipt_in(&app_dir, &receipt).map_err(|error| known(format!("receipt:{error}")))?;
    }
    let mut ownership = installation.ownership_key.clone();
    if installation.provider == host::PROVIDER_NATIVE {
        close_other_records(
            paths,
            &installation.native_id,
            &installation.arch,
            &installation.public_key,
        )
        .await?;
        ownership = native_ownership(&installation.native_id, &installation.arch, &version);
    }
    let receipt_json = String::from_utf8(bytes).map_err(|_| known("invalid_receipt"))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| known(error.to_string()))?;
    let installation_key = installation.public_key.clone();
    let revision = installation.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', version = {version}, ownership_key = {ownership},
         locator_json = {locator_json}, receipt_json = {receipt_json}, receipt_digest = {digest},
         revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL OR receipt_digest IS NOT {digest}
                    THEN revision + 1 ELSE revision END,
         problem_code = NULL, last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND revision = {revision} AND state IN ('installed', 'needs_repair')"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(known("changed"));
    }
    Ok(())
}

/// Record that a check found the app as it should be.
pub(super) async fn mark_installed(installation: &Installation) -> Result<(), Failure> {
    let installation_key = installation.public_key.clone();
    let revision = installation.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'installed',
         revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
         problem_code = NULL, last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND revision = {revision} AND state IN ('installed', 'needs_repair')"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(known("changed"));
    }
    Ok(())
}

pub(super) async fn mark_problem(installation: &Installation, code: &str) -> Result<(), Failure> {
    let installation_key = installation.public_key.clone();
    let revision = installation.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'needs_repair',
         revision = CASE WHEN state <> 'needs_repair' OR problem_code IS NOT {code} THEN revision + 1 ELSE revision END,
         problem_code = {code}, last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND revision = {revision} AND state IN ('installed', 'needs_repair')"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(known("changed"));
    }
    Ok(())
}

pub(super) fn native_ownership(native_id: &str, arch: &str, version: &str) -> String {
    sha256_hex(format!("ownership\0native\0{native_id}\0{arch}\0{version}"))
}

/// A host package is installed once, so only one record may describe it.
pub(super) async fn close_other_records(
    paths: &DesktopPaths,
    native_id: &str,
    arch: &str,
    keep: &str,
) -> Result<(), Failure> {
    let others = Installation::query()
        .filter(Installation::provider.eq(host::PROVIDER_NATIVE))
        .filter(Installation::native_id.eq(native_id))
        .filter(Installation::arch.eq(arch))
        .filter(Installation::public_key.ne(keep))
        .filter(Installation::state.is_in(["installed".to_owned(), "needs_repair".to_owned()].to_vec()))
        .get()
        .await
        .map_err(|error| known(format!("database:{error}")))?;
    for other in others {
        let key = other.public_key;
        db::query!(
            "UPDATE installations SET state = 'removed', revision = revision + 1, problem_code = NULL,
             removed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {key} AND state IN ('installed', 'needs_repair')"
        )
        .update()
        .await
        .map_err(|error| known(format!("database:{error}")))?;
        keep_unknown_files(paths, &key).map_err(|error| known(format!("storage:{error}")))?;
    }
    Ok(())
}

/// Plan the removal of a record whose app is already gone.
pub(super) async fn plan_forget(installation: &Installation, operation_key: &str) -> Result<RemovePlan, PlanFailure> {
    if !can_forget(installation) {
        return Err(PlanFailure::new(
            "not_missing",
            "check this app first; only the record of a missing app can be removed this way",
        ));
    }
    let receipt = parse_stored_receipt(installation);
    still_gone(receipt.as_ref())
        .await
        .map_err(|code| PlanFailure::new(code, "the app is present again or cannot be checked; check it again"))?;
    Ok(RemovePlan {
        installation_key: installation.public_key.clone(),
        operation_key: operation_key.to_owned(),
        mode: FORGET.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        version: installation.version.clone(),
        location_label: format!("apps/{}/", installation.public_key),
        retained_data_label: "Installed packages and app data are not touched".to_owned(),
        exports: receipt.as_ref().map(export_names).unwrap_or_default(),
        observed_pin: None,
        required_acknowledgements: Vec::new(),
        effects: vec![
            "Remove only AIO PAC Manager's record of this app".to_owned(),
            "Do not run a package manager".to_owned(),
            format!(
                "Move files the manager did not create to user-data/{}/kept-files",
                installation.public_key
            ),
        ],
        warnings: Vec::new(),
    })
}

fn can_forget(installation: &Installation) -> bool {
    installation.state == "needs_repair"
        && installation
            .problem_code
            .as_deref()
            .is_some_and(|code| RECORD_ONLY.contains(&code))
}

/// A damaged record names nothing to look for, so it never blocks its own removal.
async fn still_gone(receipt: Option<&Receipt>) -> Result<(), &'static str> {
    let Some(receipt) = receipt else {
        return Ok(());
    };
    match observe_record(receipt).await {
        Observed::Absent(_) | Observed::Different(_) => Ok(()),
        Observed::Exact | Observed::Updated(_) => Err("present_again"),
        Observed::Unavailable(code) => Err(code),
    }
}

pub(super) async fn apply_forget(paths: &DesktopPaths, applications: &Path, plan: &RemovePlan) -> Result<(), Failure> {
    let _lock = change_lock(paths, &plan.installation_key)?;
    let installation = load_unchanged(&plan.installation_key, plan.revision).await?;
    if !can_forget(&installation) {
        return Err(known("not_missing"));
    }
    let receipt = parse_stored_receipt(&installation);
    still_gone(receipt.as_ref()).await.map_err(known)?;
    begin_removing(&installation).await?;
    finish_record_removal(paths, applications, &installation, receipt.as_ref()).await
}

/// Every step can run again after a stop.
pub(super) async fn finish_record_removal(
    paths: &DesktopPaths,
    applications: &Path,
    installation: &Installation,
    receipt: Option<&Receipt>,
) -> Result<(), Failure> {
    if installation.provider == crate::services::packages::guest::PROVIDER {
        crate::services::packages::guest::remove_app_container(&installation.public_key)
            .await
            .map_err(|error| Failure::Unknown(error.code.to_owned()))?;
    }
    match receipt {
        Some(receipt) => withdraw_exports(paths, applications, &installation.public_key, receipt),
        // Its content cannot be verified any more, so the menu entry is kept as a file.
        None => match applications.join(export_name(&installation.public_key)) {
            entry if entry.exists() => keep_file(paths, &installation.public_key, &entry),
            _ => Ok(()),
        },
    }
    .map_err(|error| Failure::Unknown(format!("exports:{error}")))?;
    keep_unknown_files(paths, &installation.public_key)
        .map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    mark_removed(&installation.public_key).await
}

pub(super) async fn observe_forget(plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    match installation.state.as_str() {
        "removed" => Observation::Absent,
        "removing" => {
            let Some(receipt) = parse_stored_receipt(&installation) else {
                return Observation::Absent;
            };
            match observe_record(&receipt).await {
                Observed::Absent(_) | Observed::Different(_) => Observation::Absent,
                Observed::Exact | Observed::Updated(_) => Observation::Exact,
                Observed::Unavailable(_) => Observation::Unknown,
            }
        }
        _ => Observation::Exact,
    }
}

pub(super) async fn complete_removal(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &RemovePlan,
) -> Result<(), Failure> {
    let installation = load_row(&plan.installation_key).await?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(known("not_removing"));
    }
    let receipt = parse_stored_receipt(&installation);
    finish_record_removal(paths, applications, &installation, receipt.as_ref()).await
}

/// Put back the row of a removal that stopped while the app is still there.
pub(super) async fn restore_removal(plan: &RemovePlan) -> Result<(), Failure> {
    let installation = load_row(&plan.installation_key).await?;
    if installation.state != "removing" {
        return Ok(());
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| known("invalid_receipt"))?;
    let (state, problem) = match observe_record(&receipt).await {
        Observed::Exact | Observed::Updated(_) => ("installed", "interrupted_removal"),
        Observed::Different(code) => ("needs_repair", code),
        Observed::Absent(_) | Observed::Unavailable(_) => return Err(known("restore_unsafe")),
    };
    let installation_key = plan.installation_key.clone();
    db::query!(
        "UPDATE installations SET state = {state}, revision = revision + 1, problem_code = {problem},
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    Ok(())
}

/// What a stopped removal looks like: `Absent` can finish, `Exact` can be put back.
pub(super) async fn observe_removal(plan: &RemovePlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    match installation.state.as_str() {
        "removed" => return Observation::Absent,
        "removing" => {}
        // The removal stopped before it changed anything.
        _ => return Observation::Exact,
    }
    let Some(receipt) = parse_stored_receipt(&installation) else {
        return Observation::Different;
    };
    match observe_record(&receipt).await {
        Observed::Absent(_) => Observation::Absent,
        Observed::Exact | Observed::Updated(_) | Observed::Different(_) => Observation::Exact,
        Observed::Unavailable(_) => Observation::Unknown,
    }
}

/// The version or commit a removal review showed, so apply can refuse a later change.
pub(super) fn pin_of(recorded: &Locator, seen: &Observed) -> Result<String, PlanFailure> {
    match (seen, recorded) {
        (Observed::Updated(found), _) => Ok(found.clone()),
        (Observed::Exact, Locator::Native { version, .. }) => Ok(version.clone()),
        (Observed::Exact, Locator::Flatpak { commit, .. }) => Ok(commit.clone()),
        (Observed::Exact, Locator::Guest { image_id, .. }) => Ok(image_id.clone()),
        (Observed::Absent(code), _) => Err(PlanFailure::new(
            code,
            "this app was removed outside AIO PAC Manager; check it, then remove its record",
        )),
        (Observed::Different(code), _) => Err(PlanFailure::new(
            code,
            "a different app is installed under this name; check it, then remove its record",
        )),
        (Observed::Unavailable(code), _) => Err(PlanFailure::new(
            code,
            "the package manager for this app did not answer; try again",
        )),
        _ => Err(PlanFailure::new("invalid_locator", "the recorded entry is not usable")),
    }
}

/// Stop when the app changed after the user reviewed its removal.
pub(super) async fn require_reviewed(plan: &RemovePlan, receipt: &Receipt) -> Result<(), Failure> {
    let seen = observe_record(receipt).await;
    let pin = pin_of(&receipt.locator, &seen).map_err(|error| known(error.code))?;
    if plan.observed_pin.as_deref().is_some_and(|reviewed| reviewed != pin) {
        return Err(known("changed"));
    }
    Ok(())
}

pub(super) async fn begin_removing(installation: &Installation) -> Result<(), Failure> {
    let installation_key = installation.public_key.clone();
    let revision = installation.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND revision = {revision} AND state IN ('installed', 'needs_repair')"
    )
    .update()
    .await
    .map_err(|error| known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(known("changed"));
    }
    Ok(())
}

/// Undo `begin_removing` after a package manager refused to remove the app.
pub(super) async fn undo_removing(installation: &Installation) {
    let installation_key = installation.public_key.clone();
    let state = installation.state.clone();
    let _ = db::query!(
        "UPDATE installations SET state = {state}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state = 'removing'"
    )
    .update()
    .await;
}

pub(super) async fn mark_removed(installation_key: &str) -> Result<(), Failure> {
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

pub(super) fn change_lock(
    paths: &DesktopPaths,
    installation_key: &str,
) -> Result<crate::services::library::AppLock, Failure> {
    app_lock(paths, installation_key, true, false).map_err(|error| match error {
        crate::services::library::LibraryError::InUse => known("in_use"),
        other => known(format!("lock_failed:{other}")),
    })
}

pub(super) async fn load_row(installation_key: &str) -> Result<Installation, Failure> {
    load_installation(installation_key)
        .await
        .map_err(|error| known(format!("database:{error}")))?
        .ok_or_else(|| known("unknown_installation"))
}

pub(super) async fn load_unchanged(installation_key: &str, revision: i64) -> Result<Installation, Failure> {
    let installation = load_row(installation_key).await?;
    if installation.state == "removed" {
        return Err(known("already_removed"));
    }
    if installation.revision != revision {
        return Err(known("changed"));
    }
    Ok(installation)
}

/// Where files the manager did not create are kept when their app folder goes.
fn kept_files(paths: &DesktopPaths, installation_key: &str) -> PathBuf {
    paths.user_data.join(installation_key).join("kept-files")
}

/// Move one path into `kept-files` without replacing anything already there.
pub(super) fn keep_file(paths: &DesktopPaths, installation_key: &str, from: &Path) -> std::io::Result<()> {
    let target = kept_files(paths, installation_key);
    crate::services::library::ensure_private_dir(&target).map_err(std::io::Error::other)?;
    let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for attempt in 0..1000 {
        let to = if attempt == 0 {
            target.join(&name)
        } else {
            target.join(format!("{name}.{attempt}"))
        };
        match rename_no_replace(from, &to) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            other => return other,
        }
    }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

/// Remove menu entries the manager wrote. An edited one is kept, not deleted.
pub(super) fn withdraw_exports(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    receipt: &Receipt,
) -> std::io::Result<()> {
    for export in &receipt.exports {
        if export.kind != "desktop" || export.name.contains(['/', '\\']) {
            continue;
        }
        let path = applications.join(&export.name);
        match fs::read(&path) {
            Ok(bytes) if sha256_hex(&bytes) == export.digest => fs::remove_file(&path)?,
            Ok(_) => keep_file(paths, installation_key, &path)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Empty the app folder: delete the manager's own files and keep anything else.
pub(super) fn keep_unknown_files(paths: &DesktopPaths, installation_key: &str) -> std::io::Result<()> {
    let app_dir = paths.app_dir(installation_key);
    let entries = match fs::read_dir(&app_dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let own = matches!(
            name.as_str(),
            "manifest.json" | "launch.desktop" | "inventory.json" | "icon.png" | super::accepted_files::NEXT_INVENTORY
        ) || (name.starts_with(".manifest-") && name.ends_with(".tmp"));
        if own && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        } else {
            keep_file(paths, installation_key, &entry.path())?;
        }
    }
    fs::remove_dir(&app_dir)
}

pub(super) fn known(code: impl Into<String>) -> Failure {
    Failure::Known(code.into())
}
