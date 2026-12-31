//! Updating an AppImage or archive app in place.
//!
//! The new version is built next to the app and the two folders are swapped in
//! one step, so the app folder always holds one complete version. After the
//! swap the old version waits in `staging/<operationKey>/entry` until the
//! update is recorded. The menu entry is never rewritten.

use std::collections::BTreeMap;

use super::outside::{keep_file, known, load_row};
use super::own_files::{ACK_CHANGED_FILES, Changes, listed};
use super::*;
use crate::services::library::{Locator, sha256_file};
use crate::services::packages::archive::{self, EntryKind, Inventory, InventoryEntry, SinceInstall};
use crate::services::update_operation::{
    FileUpdate, UpdateDetails, UpdateIdentity, UpdateObservation, UpdatePlan, UpdateRequest, UpdatedCopy,
};
use crate::services::updates::portable_version;

const ACK_NEW_ENTRY: &str = "new_main_file";
/// Room to leave free on top of the new version.
const SPACE_MARGIN: u64 = 64 * 1024 * 1024;

/// What the new file contains, read without running it.
struct Contents {
    native_id: Option<String>,
    version: Option<String>,
    inventory: Inventory,
    wrapper: Option<String>,
    icon: Option<Vec<u8>>,
    entry: Option<String>,
    choices: Vec<String>,
    bytes: u64,
}

fn read_contents(provider: &str, input: &Path, name: &str, sha256: &str) -> Result<Contents, PlanFailure> {
    if provider == PROVIDER {
        let info = appimage::inspect(input).map_err(image_failure)?;
        let inventory = Inventory::parse(inventory_json(sha256, info.size).as_bytes())
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        return Ok(Contents {
            native_id: info.metadata.native_id,
            version: info.metadata.version,
            inventory,
            wrapper: None,
            icon: info.icon.filter(|bytes| bytes.len() <= ICON_LIMIT),
            entry: Some("app.AppImage".to_owned()),
            choices: Vec::new(),
            bytes: info.size,
        });
    }
    if let Some(failure) = tar_family_refusal(input, name) {
        return Err(failure);
    }
    let preview = archive::inspect(input).map_err(|error| PlanFailure::new(error.code, error.message))?;
    Ok(Contents {
        native_id: preview.metadata.native_id,
        version: preview.metadata.version,
        inventory: preview.inventory,
        wrapper: preview.wrapper,
        icon: preview.metadata.icon,
        entry: preview.entry,
        choices: preview.choices,
        bytes: preview.total_bytes,
    })
}

fn relative(path: &str) -> &str {
    path.strip_prefix("payload/").unwrap_or(path)
}

fn main_file(receipt: &Receipt) -> Result<&str, Failure> {
    match &receipt.locator {
        Locator::Portable { entry, .. } => Ok(relative(entry)),
        _ => Err(known("invalid_locator")),
    }
}

fn refused(failure: PlanFailure) -> Failure {
    Failure::Known(failure.code.to_owned())
}

fn inventory_of(folder: &Path, receipt: &Receipt) -> Result<Inventory, Failure> {
    let bytes = fs::read(folder.join("inventory.json")).map_err(|_| known("missing_inventory"))?;
    if Some(sha256_hex(&bytes)) != receipt.inventory_digest {
        return Err(known("invalid_inventory"));
    }
    Inventory::parse(&bytes).map_err(|_| known("invalid_inventory"))
}

/// The new version's files plus the user's own files that still fit.
fn with_user_files(new: &Inventory, old: &Inventory) -> (Inventory, Vec<String>, Vec<String>) {
    let mut merged: BTreeMap<String, InventoryEntry> = new
        .paths
        .iter()
        .map(|entry| (relative(&entry.path).to_owned(), entry.clone()))
        .collect();
    let (mut carried, mut conflicts) = (Vec::new(), Vec::new());
    let mut added: Vec<&InventoryEntry> = old
        .paths
        .iter()
        .filter(|entry| entry.since_install == Some(SinceInstall::Added))
        .collect();
    // Parents come before their files.
    added.sort_by(|left, right| relative(&left.path).cmp(relative(&right.path)));
    for entry in added {
        let path = relative(&entry.path);
        let parent_fits = path
            .rsplit_once('/')
            .is_none_or(|(parent, _)| merged.get(parent).is_some_and(|entry| entry.kind == EntryKind::Dir));
        match merged.get(path) {
            Some(taken) if taken.kind == EntryKind::Dir && entry.kind == EntryKind::Dir => {}
            None if parent_fits => {
                merged.insert(path.to_owned(), entry.clone());
                if entry.kind == EntryKind::File {
                    carried.push(path.to_owned());
                }
            }
            _ if entry.kind == EntryKind::File => conflicts.push(path.to_owned()),
            _ => {}
        }
    }
    (Inventory::new(merged.into_values().collect()), carried, conflicts)
}

fn installed_exactly(paths: &DesktopPaths, installation: &Installation) -> Result<(), Failure> {
    verify_installed_copy(
        paths,
        Path::new(""),
        &installation.public_key,
        "installed",
        installation.receipt_json.as_deref(),
        installation.receipt_digest.as_deref(),
    )
    .map(|_| ())
    .map_err(|_| known("check_app_first"))
}

/// Same app and a newer version, proved by the file itself.
fn require_successor(installation: &Installation, contents: &Contents) -> Result<String, Failure> {
    let id = contents.native_id.as_deref().filter(|id| !id.starts_with("local."));
    let Some(id) = id.filter(|_| !installation.native_id.starts_with("local.")) else {
        return Err(known("no_verified_update_path"));
    };
    if id != installation.native_id {
        return Err(known("different_app"));
    }
    let version = contents
        .version
        .clone()
        .ok_or_else(|| known("no_verified_update_path"))?;
    let (Some(new), Some(old)) = (portable_version(&version), portable_version(&installation.version)) else {
        return Err(known("no_verified_update_path"));
    };
    if new <= old {
        return Err(known("not_newer"));
    }
    Ok(version)
}

pub(super) async fn plan(paths: &DesktopPaths, request: &UpdateRequest) -> Result<UpdateDetails, Failure> {
    let installation = &request.installation;
    let (folders, row) = (paths.clone(), installation.clone());
    blocking(move || installed_exactly(&folders, &row)).await?;

    let (intake_key, name, sha256) = match (&request.candidate, &request.file) {
        (Some(candidate), None) => {
            let prepared = crate::services::catalog::prepare_offer(
                paths,
                &request.operation_key,
                &Intent {
                    offer_key: candidate.offer_key.clone(),
                    generation: candidate.generation.clone(),
                    source_revision: candidate.source_revision,
                    ..Intent::default()
                },
            )
            .await
            .map_err(|failure| known(failure.code))?;
            if prepared.provider != installation.provider
                || Some(&prepared.source_sha256) != candidate.artifact_pin.as_ref()
            {
                return Err(known("candidate_changed"));
            }
            (prepared.intake_key, prepared.source_name, prepared.source_sha256)
        }
        (None, Some(file)) => {
            // A signed app only takes the file its own source signed.
            if installation.source_key.is_some() {
                return Err(known("signed_source_required"));
            }
            if file.provider != installation.provider {
                return Err(known("different_format"));
            }
            (file.intake_key.clone(), file.name.clone(), file.sha256.clone())
        }
        _ => return Err(known("invalid_request")),
    };
    require_key(&intake_key).map_err(|()| known("invalid_request"))?;
    let input = paths.staging_root(&intake_key).join("input");
    let app_dir = paths.app_dir(&installation.public_key);
    let (provider, receipt) = (installation.provider.clone(), request.receipt.clone());
    let (staged, label, expected) = (input, name.clone(), sha256.clone());
    let (contents, old) = blocking(move || {
        verify_staged_file(&staged).map_err(refused)?;
        if sha256_file(&staged).map_err(|_| known("missing_input"))? != expected {
            return Err(known("input_changed"));
        }
        let contents = read_contents(&provider, &staged, &label, &expected).map_err(refused)?;
        Ok((contents, inventory_of(&app_dir, &receipt)?))
    })
    .await?;

    let version = match &request.candidate {
        Some(candidate) => candidate
            .candidate_version
            .clone()
            .ok_or_else(|| known("candidate_changed"))?,
        None => require_successor(installation, &contents)?,
    };
    let native_id = contents
        .native_id
        .clone()
        .unwrap_or_else(|| format!("local.{}", &sha256[..16]));
    if native_id != installation.native_id && !installation.native_id.starts_with("local.") {
        return Err(known("different_app"));
    }
    let slot = ownership_key(&native_id, &installation.arch);
    if slot != installation.ownership_key {
        slots::require_free(&slot).await?;
    }

    let current = main_file(&request.receipt)?;
    let main =
        |path: &str| contents.entry.as_deref() == Some(path) || contents.choices.iter().any(|choice| choice == path);
    let mut details = UpdateDetails {
        download_bytes: request.candidate.is_some().then(|| size_of(paths, &intake_key)),
        disk_bytes: Some(contents.bytes),
        ..UpdateDetails::default()
    };
    let entry = if main(current) {
        current.to_owned()
    } else {
        let entry = contents.entry.clone().ok_or_else(|| known("main_file_missing"))?;
        details
            .warnings
            .push(format!("The new version starts {entry} instead of {current}."));
        details.required_acknowledgements.push(ACK_NEW_ENTRY.to_owned());
        entry
    };

    let (inventory, carried, conflicts) = with_user_files(&contents.inventory, &old);
    let changed: Vec<String> = old
        .paths
        .iter()
        .filter(|entry| entry.since_install == Some(SinceInstall::Changed))
        .map(|entry| relative(&entry.path).to_owned())
        .collect();
    if !changed.is_empty() {
        details.warnings.push(format!(
            "You accepted changes to these files. The new version replaces or removes them: {}",
            listed(&changed)
        ));
        details.required_acknowledgements.push(ACK_CHANGED_FILES.to_owned());
    }
    if !carried.is_empty() {
        details.warnings.push(format!(
            "These added files are kept in the app folder: {}",
            listed(&carried)
        ));
    }
    if !conflicts.is_empty() {
        details.warnings.push(format!(
            "The new version has its own copy of these added files. Yours move to user-data/{}/kept-files: {}",
            installation.public_key,
            listed(&conflicts)
        ));
    }
    if request.file.is_some() {
        details
            .warnings
            .push("This file is not signed. Continue only if you trust where it came from.".to_owned());
    }

    let work = paths.staging_root(&intake_key).join("work");
    let storage = |error: std::io::Error| known(format!("storage:{error}"));
    fs::create_dir_all(&work).map_err(storage)?;
    set_mode(&work, 0o700).map_err(storage)?;
    let bytes = inventory.to_json().map_err(|error| known(error.code))?;
    write_plan_file(&work.join("inventory.json"), &bytes).map_err(refused)?;
    match &contents.icon {
        Some(icon) => write_plan_file(&work.join("icon.png"), icon).map_err(refused)?,
        None => drop(fs::remove_file(work.join("icon.png"))),
    }
    details.identity = Some(UpdateIdentity {
        app_key: app_key(&native_id, &installation.arch),
        ownership_key: slot,
        native_id,
    });
    details.file = Some(FileUpdate {
        intake_key,
        name,
        sha256,
        version,
        entry,
        wrapper: contents.wrapper,
        inventory_digest: inventory.digest(),
        bytes: contents.bytes,
    });
    Ok(details)
}

fn size_of(paths: &DesktopPaths, intake_key: &str) -> u64 {
    fs::metadata(paths.staging_root(intake_key).join("input")).map_or(0, |metadata| metadata.len())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, Failure> + Send + 'static) -> Result<T, Failure> {
    laravel::task::spawn_blocking(work)
        .await
        .map_err(|error| known(format!("storage:{error}")))?
}

fn file_of(plan: &UpdatePlan) -> Result<&FileUpdate, Failure> {
    plan.details.file.as_ref().ok_or_else(|| known("invalid_plan"))
}

fn entry_dir(paths: &DesktopPaths, plan: &UpdatePlan) -> PathBuf {
    paths.staging_root(&plan.operation_key).join("entry")
}

/// True when this folder holds the version that was installed at the review.
fn is_old(folder: &Path, plan: &UpdatePlan) -> bool {
    read_receipt_in(folder).is_ok_and(|(bytes, _)| sha256_hex(&bytes) == plan.receipt_digest)
}

/// Build the complete new app folder. The installed one is only read.
pub(super) async fn prepare(paths: &DesktopPaths, plan: &UpdatePlan) -> Result<(), Failure> {
    let row = load_row(&plan.installation_key).await?;
    let (paths, plan) = (paths.clone(), plan.clone());
    blocking(move || {
        installed_exactly(&paths, &row)?;
        build(&paths, &plan)
    })
    .await
}

fn build(paths: &DesktopPaths, plan: &UpdatePlan) -> Result<(), Failure> {
    let file = file_of(plan)?;
    let app_dir = paths.app_dir(&plan.installation_key);
    let staging = paths.staging_root(&file.intake_key);
    let input = staging.join("input");
    if sha256_file(&input).map_err(|_| known("input_expired"))? != file.sha256 {
        return Err(known("input_changed"));
    }
    let inventory_bytes = fs::read(staging.join("work/inventory.json")).map_err(|_| known("input_expired"))?;
    if sha256_hex(&inventory_bytes) != file.inventory_digest {
        return Err(known("input_changed"));
    }
    let inventory = Inventory::parse(&inventory_bytes).map_err(|error| known(error.code))?;
    let (users, shipped): (Vec<_>, Vec<_>) = inventory
        .paths
        .into_iter()
        .partition(|entry| entry.since_install.is_some());

    let space = rustix::fs::statvfs(&paths.staging).map_err(|error| known(format!("storage:{error}")))?;
    let needed = file.bytes + users.iter().map(|entry| entry.bytes).sum::<u64>() + SPACE_MARGIN;
    if space.f_bavail.saturating_mul(space.f_frsize) < needed {
        return Err(known("not_enough_space"));
    }

    let entry_dir = entry_dir(paths, plan);
    discard_portable_entry(paths, &plan.operation_key);
    let payload = entry_dir.join("payload");
    fs::create_dir_all(&payload).map_err(io_failure)?;
    set_mode(&entry_dir, 0o700).map_err(io_failure)?;
    set_mode(&payload, 0o700).map_err(io_failure)?;
    if plan.provider == PROVIDER {
        let target = payload.join("app.AppImage");
        if copy_and_hash(&input, &target)? != file.sha256 {
            return Err(known("input_changed"));
        }
        set_mode(&target, 0o500).map_err(io_failure)?;
    } else {
        archive::extract(
            &input,
            &payload,
            file.wrapper.as_deref(),
            &Inventory::new(shipped),
            archive::ArchiveLimits::default(),
        )
        .map_err(|error| known(error.code))?;
    }
    for entry in &users {
        let (from, to) = (
            app_dir.join("payload").join(relative(&entry.path)),
            payload.join(relative(&entry.path)),
        );
        match entry.kind {
            EntryKind::Dir => fs::create_dir(&to).map_err(io_failure)?,
            EntryKind::File => drop(copy_and_hash(&from, &to)?),
        }
    }
    // Folders last, so a read-only one can still be filled.
    for entry in users.iter().rev() {
        set_mode(&payload.join(relative(&entry.path)), entry.mode).map_err(io_failure)?;
    }

    // The same bytes, so the menu entry stays valid and an edited one stays the user's.
    let launcher = fs::read(app_dir.join("launch.desktop")).map_err(|_| known("check_app_first"))?;
    write_private(&entry_dir.join("launch.desktop"), &launcher, 0o600)?;
    if let Ok(old_icon) = fs::read(app_dir.join("icon.png")) {
        let icon = fs::read(staging.join("work/icon.png")).unwrap_or(old_icon);
        write_private(&entry_dir.join("icon.png"), &icon, 0o600)?;
    }
    write_private(&entry_dir.join("inventory.json"), &inventory_bytes, 0o600)?;
    let (_, mut receipt) = read_receipt_in(&app_dir).map_err(|_| known("check_app_first"))?;
    receipt.generation += 1;
    receipt.locator = locator(file);
    receipt.inventory_digest = Some(file.inventory_digest.clone());
    write_receipt_in(&entry_dir, &receipt).map_err(|error| known(format!("receipt:{error}")))?;
    sync_tree(&entry_dir).map_err(io_failure)?;
    verify_inventory(&entry_dir, &receipt).map_err(known)?;
    require_executable(&entry_dir.join("payload").join(&file.entry))
}

fn locator(file: &FileUpdate) -> Locator {
    let folder = file.entry.rsplit_once('/').map(|(folder, _)| folder);
    Locator::Portable {
        entry: format!("payload/{}", file.entry),
        working_dir: (file.entry != "app.AppImage")
            .then(|| folder.map_or_else(|| "payload".to_owned(), |folder| format!("payload/{folder}"))),
    }
}

/// Files and folders reach the disk before the swap makes them the app.
fn sync_tree(folder: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        } else {
            File::open(entry.path())?.sync_all()?;
        }
    }
    sync_dir(folder)
}

/// Swap the two folders in one step.
fn swap(paths: &DesktopPaths, plan: &UpdatePlan) -> std::io::Result<()> {
    let staging = paths.staging_root(&plan.operation_key);
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        staging.join("entry"),
        rustix::fs::CWD,
        paths.app_dir(&plan.installation_key),
        rustix::fs::RenameFlags::EXCHANGE,
    )?;
    sync_dir(&paths.apps)?;
    sync_dir(&staging)
}

pub(super) async fn apply(paths: &DesktopPaths, plan: &UpdatePlan) -> Result<(), Failure> {
    let row = load_row(&plan.installation_key).await?;
    let (paths, plan) = (paths.clone(), plan.clone());
    blocking(move || {
        installed_exactly(&paths, &row).map_err(|_| known("changed"))?;
        pause("AIO_S28B_PAUSE_BEFORE_SWITCH_MS");
        swap(&paths, &plan).map_err(|error| known(format!("publish:{error}")))?;
        pause("AIO_S28B_PAUSE_AFTER_SWITCH_MS");
        Ok(())
    })
    .await
}

pub(super) async fn observe(paths: &DesktopPaths, plan: &UpdatePlan) -> UpdateObservation {
    let (paths, plan) = (paths.clone(), plan.clone());
    laravel::task::spawn_blocking(move || look(&paths, &plan))
        .await
        .unwrap_or(UpdateObservation::Unavailable("unreadable_files"))
}

fn look(paths: &DesktopPaths, plan: &UpdatePlan) -> UpdateObservation {
    let Some(file) = &plan.details.file else {
        return UpdateObservation::Unavailable("invalid_plan");
    };
    let app_dir = paths.app_dir(&plan.installation_key);
    let receipt = match read_receipt_in(&app_dir) {
        Ok((_, receipt)) => receipt,
        Err(_) if app_dir.exists() => return UpdateObservation::Changed("missing_receipt"),
        Err(_) => return UpdateObservation::Changed("missing_entry"),
    };
    if let Err(code) = verify_inventory(&app_dir, &receipt) {
        return UpdateObservation::Changed(code);
    }
    if is_old(&app_dir, plan) {
        return UpdateObservation::Old;
    }
    if receipt.inventory_digest.as_ref() != Some(&file.inventory_digest) {
        return UpdateObservation::Changed("changed_outside");
    }
    UpdateObservation::New(UpdatedCopy {
        locator: locator(file),
        inventory_digest: receipt.inventory_digest,
        exports: receipt.exports,
    })
}

/// Go back to the old version and delete the new one.
pub(super) async fn discard(paths: &DesktopPaths, plan: &UpdatePlan) -> Result<(), Failure> {
    let (paths, plan) = (paths.clone(), plan.clone());
    blocking(move || {
        let unfinished = |error: std::io::Error| Failure::Unknown(format!("cleanup:{error}"));
        let (staged, app_dir) = (entry_dir(&paths, &plan), paths.app_dir(&plan.installation_key));
        if is_old(&staged, &plan) && !is_old(&app_dir, &plan) {
            // The swap happened, but what is in the app folder is not usable.
            if app_dir.exists() {
                swap(&paths, &plan).map_err(unfinished)?;
            } else {
                rename_no_replace(&staged, &app_dir).map_err(unfinished)?;
                sync_dir(&paths.apps).map_err(unfinished)?;
            }
        }
        drop_copy(&paths, &plan).map_err(unfinished)
    })
    .await
}

/// Delete the old version after the new one was recorded.
pub(super) async fn retire(paths: &DesktopPaths, plan: &UpdatePlan) -> Result<(), Failure> {
    let (paths, plan) = (paths.clone(), plan.clone());
    blocking(move || drop_copy(&paths, &plan).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))).await
}

/// Delete the copy in staging. Its files that did not come with the app are
/// kept, unless the app folder has the same ones.
fn drop_copy(paths: &DesktopPaths, plan: &UpdatePlan) -> std::io::Result<()> {
    let staged = entry_dir(paths, plan);
    let app_dir = paths.app_dir(&plan.installation_key);
    if let Ok((_, receipt)) = read_receipt_in(&staged) {
        for name in Changes::find(&staged, &receipt)?.added {
            if !same(&staged.join(&name), &app_dir.join(&name))? {
                keep_file(paths, &plan.installation_key, &staged.join(&name))?;
            }
        }
    }
    match fs::remove_dir_all(paths.staging_root(&plan.operation_key)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Everything in `left` is also in `right`, with the same content.
fn same(left: &Path, right: &Path) -> std::io::Result<bool> {
    let Ok(other) = fs::symlink_metadata(right) else {
        return Ok(false);
    };
    let kind = fs::symlink_metadata(left)?.file_type();
    if kind.is_file() && other.is_file() {
        let digest = |path| sha256_file(path).map_err(std::io::Error::other);
        return Ok(digest(left)? == digest(right)?);
    }
    if !(kind.is_dir() && other.is_dir()) {
        return Ok(false);
    }
    for entry in fs::read_dir(left)? {
        let entry = entry?;
        if !same(&entry.path(), &right.join(entry.file_name()))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Lab fault injection for the stop tests. Release builds ignore it.
fn pause(name: &str) {
    #[cfg(debug_assertions)]
    if let Some(milliseconds) = std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(milliseconds.min(30_000)));
    }
    #[cfg(not(debug_assertions))]
    let _ = name;
}
