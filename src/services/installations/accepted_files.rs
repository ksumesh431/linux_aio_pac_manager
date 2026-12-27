//! Letting an AppImage or archive app open again after its own files changed.
//!
//! The user accepts one exact state of the files. It becomes the list that
//! launch checks against. Accepted files keep a mark, so a later removal still
//! treats them as the user's.

use std::collections::BTreeMap;

use super::outside::{change_lock, known, load_row, load_unchanged};
use super::own_files::listed;
use super::*;
use crate::services::library::{receipt_bytes, replace_receipt_in, sha256_file};
use crate::services::packages::archive::{EntryKind, Inventory, InventoryEntry, SinceInstall};

pub(super) const MODE: &str = "accept";
/// The new list of files until the database refers to it.
pub(super) const NEXT_INVENTORY: &str = "inventory.next.json";
const ACK_ACCEPT: &str = "accept_changed_files";

/// The list of files the receipt vouches for.
fn recorded(app_dir: &Path, receipt: &Receipt) -> Result<Inventory, &'static str> {
    let bytes = fs::read(app_dir.join("inventory.json")).map_err(|_| "missing_inventory")?;
    if Some(sha256_hex(&bytes)) != receipt.inventory_digest {
        return Err("invalid_inventory");
    }
    Inventory::parse(&bytes).map_err(|_| "invalid_inventory")
}

fn relative(entry: &InventoryEntry) -> &str {
    entry.path.strip_prefix("payload/").unwrap_or(&entry.path)
}

/// Read every file of the app and note how it differs from the recorded list.
fn scan(app_dir: &Path, recorded: &Inventory) -> Result<Inventory, &'static str> {
    let known: BTreeMap<&str, &InventoryEntry> = recorded.paths.iter().map(|entry| (relative(entry), entry)).collect();
    let payload = app_dir.join("payload");
    let mut entries = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(payload.join(&folder)).map_err(|_| "missing_payload")? {
            let item = item.map_err(|_| "unreadable_files")?;
            let name = item.file_name().into_string().map_err(|_| "unsupported_files")?;
            let path = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            if !safe_relative(&path) {
                return Err("unsupported_files");
            }
            let metadata = fs::symlink_metadata(item.path()).map_err(|_| "unreadable_files")?;
            let (kind, bytes, sha256) = if metadata.is_dir() {
                folders.push(path.clone());
                (EntryKind::Dir, 0, None)
            } else if metadata.is_file() {
                let digest = sha256_file(&item.path()).map_err(|_| "unreadable_files")?;
                (EntryKind::File, metadata.len(), Some(digest))
            } else {
                return Err("unsupported_files");
            };
            let since_install = match known.get(path.as_str()) {
                Some(before) if before.kind != kind => Some(SinceInstall::Added),
                Some(before) if kind == EntryKind::File && before.sha256 != sha256 => {
                    before.since_install.or(Some(SinceInstall::Changed))
                }
                Some(before) => before.since_install,
                None => Some(SinceInstall::Added),
            };
            entries.push(InventoryEntry {
                path,
                kind,
                mode: metadata.permissions().mode() & 0o777,
                bytes,
                sha256,
                since_install,
            });
        }
    }
    Ok(Inventory::new(entries))
}

/// What the user is asked to accept, one line per kind of change.
fn differences(before: &Inventory, after: &Inventory) -> Vec<String> {
    let old: BTreeMap<&str, &InventoryEntry> = before.paths.iter().map(|entry| (relative(entry), entry)).collect();
    let new: BTreeMap<&str, &InventoryEntry> = after.paths.iter().map(|entry| (relative(entry), entry)).collect();
    let (mut changed, mut added, mut permissions) = (Vec::new(), Vec::new(), Vec::new());
    for (path, entry) in &new {
        match old.get(path) {
            None => added.push((*path).to_owned()),
            Some(was) if was.kind != entry.kind || was.sha256 != entry.sha256 => changed.push((*path).to_owned()),
            Some(was) if was.mode != entry.mode => permissions.push((*path).to_owned()),
            Some(_) => {}
        }
    }
    let deleted: Vec<String> = old
        .keys()
        .filter(|path| !new.contains_key(*path))
        .map(|path| (*path).to_owned())
        .collect();
    [
        ("Changed", changed),
        ("Added", added),
        ("Deleted", deleted),
        ("Permissions changed", permissions),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(label, names)| format!("{label}: {}", listed(&names)))
    .collect()
}

/// The new list, if the app could open with it.
fn acceptable(app_dir: &Path, receipt: &Receipt) -> Result<(Inventory, Vec<String>), &'static str> {
    let before = recorded(app_dir, receipt)?;
    let after = scan(app_dir, &before)?;
    let crate::services::library::Locator::Portable { entry, .. } = &receipt.locator else {
        return Err("invalid_locator");
    };
    let main = entry.strip_prefix("payload/").unwrap_or(entry);
    if !after
        .paths
        .iter()
        .any(|entry| entry.path == main && entry.kind == EntryKind::File)
    {
        return Err("missing_payload");
    }
    require_executable(&app_dir.join(entry)).map_err(|_| "not_executable")?;
    let differences = differences(&before, &after);
    if differences.is_empty() {
        return Err("nothing_changed");
    }
    Ok((after, differences))
}

fn refusal(code: &'static str) -> PlanFailure {
    let message = match code {
        "nothing_changed" => "the files match the manager's record again; run Check",
        "missing_payload" => "the app's main file is missing, so it cannot open; remove the app instead",
        "not_executable" => "the app's main file is not executable, so it cannot open; remove the app instead",
        "unsupported_files" => "the app folder contains a link or special file; delete it or remove the app",
        "unreadable_files" => "some files in the app folder cannot be read",
        _ => "the manager's list of original files is damaged; remove the app instead",
    };
    PlanFailure::new(code, message)
}

pub(super) async fn plan(paths: &DesktopPaths, installation: &Installation) -> Result<CheckPlan, PlanFailure> {
    if !installation.can_accept_changes() {
        return Err(PlanFailure::new("nothing_changed", "check this app first"));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let app_dir = paths.app_dir(&installation.public_key);
    let (inventory, mut warnings) = blocking_plan(move || acceptable(&app_dir, &receipt).map_err(refusal)).await?;
    warnings.push(
        "The manager cannot tell whether the app or another program made these changes. Accept them only if you expected them."
            .to_owned(),
    );
    Ok(CheckPlan {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        status: "changed_files".to_owned(),
        problem_code: installation.problem_code.clone(),
        missing_exports: Vec::new(),
        effects: vec![
            "Let this app open with its files as they are now".to_owned(),
            "Ask again if its files change again".to_owned(),
            "Change none of the app's files".to_owned(),
        ],
        warnings,
        mode: Some(MODE.to_owned()),
        accepted_digest: Some(inventory.digest()),
        required_acknowledgements: vec![ACK_ACCEPT.to_owned()],
    })
}

/// The database row decides: before it is written the old list counts, after it the new one.
pub(super) async fn apply(paths: &DesktopPaths, plan: &CheckPlan) -> Result<Observation, Failure> {
    let _lock = change_lock(paths, &plan.installation_key)?;
    let installation = load_unchanged(&plan.installation_key, plan.revision).await?;
    if !installation.can_accept_changes() {
        return Err(known("changed"));
    }
    let mut receipt = parse_stored_receipt(&installation).ok_or_else(|| known("invalid_receipt"))?;
    let app_dir = paths.app_dir(&plan.installation_key);
    let (on_disk, _) = read_receipt_in(&app_dir).map_err(|_| known("missing_receipt"))?;
    if Some(sha256_hex(&on_disk)) != installation.receipt_digest {
        return Err(known("receipt_changed"));
    }
    let (folder, current) = (app_dir.clone(), receipt.clone());
    let (inventory, _) = laravel::task::spawn_blocking(move || acceptable(&folder, &current))
        .await
        .map_err(|error| known(format!("storage:{error}")))?
        .map_err(known)?;
    let digest = inventory.digest();
    if plan.accepted_digest.as_deref() != Some(digest.as_str()) {
        return Err(known("changed"));
    }

    receipt.inventory_digest = Some(digest);
    receipt.generation += 1;
    let bytes = receipt_bytes(&receipt).map_err(|error| known(format!("receipt:{error}")))?;
    let receipt_digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| known("invalid_receipt"))?;
    let next = app_dir.join(NEXT_INVENTORY);
    let _ = fs::remove_file(&next);
    write_private(
        &next,
        &inventory.to_json().map_err(|_| known("invalid_inventory"))?,
        0o600,
    )?;
    let unfinished = |error: String| Failure::Unknown(format!("acceptance:{error}"));
    replace_receipt_in(&app_dir, &receipt).map_err(|error| unfinished(error.to_string()))?;
    let installation_key = plan.installation_key.clone();
    let revision = plan.revision;
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', problem_code = NULL, receipt_json = {receipt_json},
         receipt_digest = {receipt_digest}, revision = revision + 1,
         last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND revision = {revision} AND state = 'needs_repair'"
    )
    .update()
    .await
    .map_err(|error| unfinished(error.to_string()))?;
    settle_locked(paths, &plan.installation_key).await?;
    if updated == 0 {
        return Err(known("changed"));
    }
    Ok(Observation::Exact)
}

/// `Exact`: the row holds the accepted list. `Absent`: nothing was accepted.
pub(super) async fn observe(plan: &CheckPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    let accepted = parse_stored_receipt(&installation).and_then(|receipt| receipt.inventory_digest);
    if accepted.is_some() && accepted == plan.accepted_digest {
        Observation::Exact
    } else {
        Observation::Absent
    }
}

/// Finish or undo an acceptance that stopped halfway. Safe to run again.
pub(super) async fn settle(paths: &DesktopPaths, plan: &CheckPlan) -> Result<(), Failure> {
    let _lock = change_lock(paths, &plan.installation_key)?;
    settle_locked(paths, &plan.installation_key).await
}

async fn settle_locked(paths: &DesktopPaths, installation_key: &str) -> Result<(), Failure> {
    let app_dir = paths.app_dir(installation_key);
    let next = app_dir.join(NEXT_INVENTORY);
    let Ok(bytes) = fs::read(&next) else {
        return Ok(());
    };
    let unfinished = |error: String| Failure::Unknown(format!("acceptance:{error}"));
    let next_digest = Some(sha256_hex(&bytes));
    let installation = load_row(installation_key).await?;
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| known("invalid_receipt"))?;
    if receipt.inventory_digest == next_digest {
        fs::rename(&next, app_dir.join("inventory.json")).map_err(|error| unfinished(error.to_string()))?;
    } else {
        let half_written = read_receipt_in(&app_dir).is_ok_and(|(_, on_disk)| on_disk.inventory_digest == next_digest);
        if half_written {
            replace_receipt_in(&app_dir, &receipt).map_err(|error| unfinished(error.to_string()))?;
        }
        fs::remove_file(&next).map_err(|error| unfinished(error.to_string()))?;
    }
    File::open(&app_dir)
        .and_then(|folder| folder.sync_all())
        .map_err(|error| unfinished(error.to_string()))
}
