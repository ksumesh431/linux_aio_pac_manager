//! Update one installed user app: resolve, download, then switch.
//!
//! Only the app, its own extensions and runtimes that are not installed yet may
//! change. Never pin a commit in `add_update`: Flatpak then skips its check
//! against going back to an older version.

use super::*;
use libflatpak::TransactionOperationType as Kind;
use std::collections::BTreeSet;

const NOT_CANCELLABLE: Option<&libflatpak::gio::Cancellable> = None;

/// One change this update makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateStep {
    pub install: bool,
    pub reference: String,
    pub commit: String,
    subpaths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedUpdate {
    pub commit: String,
    pub steps: Vec<UpdateStep>,
    /// Shared refs that also have a new version. They are never changed.
    pub left_alone: Vec<String>,
    pub added_permissions: Vec<String>,
    pub removed_permissions: Vec<String>,
    pub download_size: u64,
    pub installed_size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStage {
    /// Fetch and verify the new version. The installed one stays in use.
    Download,
    /// Switch to what was downloaded. Uses no network for the app itself.
    Switch,
}

/// The remote must still be there, enabled and signed.
pub fn require_update_remote(origin: &str) -> Result<(), FlatpakError> {
    let remote = find_remote(origin)?
        .ok_or_else(|| FlatpakError::new("unknown_remote", "the app's remote is not configured"))?;
    if remote.disabled {
        return Err(FlatpakError::new("remote_disabled", "the app's remote is disabled"));
    }
    if !remote.gpg_verify {
        return Err(FlatpakError::new(
            "unsigned_remote",
            "the app's remote does not verify signatures",
        ));
    }
    Ok(())
}

/// The commit the remote offers now. Reads signed metadata only.
pub fn remote_commit(origin: &str, reference: &str) -> Result<String, FlatpakError> {
    let wanted = FlatpakRef::parse(reference)?;
    user_installation()?
        .fetch_remote_ref_sync(
            origin,
            libflatpak::RefKind::App,
            &wanted.name,
            Some(&wanted.arch),
            Some(&wanted.branch),
            NOT_CANCELLABLE,
        )
        .map_err(|error| FlatpakError::new("remote_unreachable", error.to_string()))?
        .commit()
        .map(|commit| commit.to_string())
        .ok_or_else(|| FlatpakError::new("remote_unreachable", "the remote names no commit for this app"))
}

/// Ask Flatpak what an update would do. Changes nothing. `None` means up to date.
pub fn resolve_update(origin: &str, reference: &str) -> Result<Option<ResolvedUpdate>, FlatpakError> {
    require_update_remote(origin)?;
    let app = FlatpakRef::parse(reference)?;
    let transaction = new_transaction()?;
    transaction.set_no_deploy(true);
    transaction
        .add_update(&app.format(), &[], None)
        .map_err(|error| FlatpakError::new("update_unresolved", error.to_string()))?;
    let captured = Rc::new(RefCell::new(None));
    let sink = captured.clone();
    transaction.connect_ready(move |transaction| {
        *sink.borrow_mut() = Some(transaction.operations());
        false
    });
    let outcome = transaction.run(NOT_CANCELLABLE);
    match (captured.borrow_mut().take(), outcome) {
        (Some(operations), _) => classify(&app, origin, &operations),
        (None, Ok(())) => Ok(None),
        (None, Err(error)) => Err(FlatpakError::new("update_unresolved", error.to_string())),
    }
}

/// Run exactly the reviewed steps, or nothing.
pub fn run_update(origin: &str, update: &ResolvedUpdate, stage: UpdateStage) -> Result<(), FlatpakError> {
    let failed = |error: libflatpak::glib::Error| FlatpakError::new("transaction_failed", error.to_string());
    let transaction = new_transaction()?;
    transaction.set_disable_dependencies(true);
    transaction.set_disable_related(true);
    // A runtime this update adds is not one the user asked to keep.
    transaction.set_disable_auto_pin(true);
    match stage {
        UpdateStage::Download => transaction.set_no_deploy(true),
        UpdateStage::Switch => transaction.set_no_pull(true),
    }
    for step in &update.steps {
        let subpaths: Vec<&str> = step.subpaths.iter().map(String::as_str).collect();
        if step.install {
            transaction.add_install(origin, &step.reference, &subpaths)
        } else {
            transaction.add_update(&step.reference, &subpaths, None)
        }
        .map_err(failed)?;
    }
    let refused = Rc::new(RefCell::new(None::<FlatpakError>));
    let sink = refused.clone();
    let reviewed: BTreeSet<_> = update
        .steps
        .iter()
        .map(|step| (step.install, step.reference.clone(), step.commit.clone()))
        .collect();
    let expected_origin = origin.to_owned();
    transaction.connect_ready(move |transaction| {
        let now: Option<BTreeSet<_>> = transaction
            .operations()
            .iter()
            .map(|operation| {
                let install = match operation.operation_type() {
                    Kind::Install => true,
                    Kind::Update => false,
                    _ => return None,
                };
                (operation.remote()? == expected_origin.as_str()).then_some((
                    install,
                    operation.get_ref()?.to_string(),
                    operation.commit()?.to_string(),
                ))
            })
            .collect();
        let same = now.as_ref() == Some(&reviewed);
        if !same {
            *sink.borrow_mut() = Some(FlatpakError::new(
                "candidate_changed",
                "Flatpak would change something other than what was reviewed",
            ));
        }
        same
    });
    let sink = refused.clone();
    transaction.connect_operation_error(move |_, _, error, _| {
        if error.kind::<libflatpak::Error>() == Some(libflatpak::Error::Downgrade) {
            *sink.borrow_mut() = Some(FlatpakError::new("older_version", error.to_string()));
        }
        false
    });
    let outcome = transaction.run(NOT_CANCELLABLE);
    if let Some(error) = refused.borrow_mut().take() {
        return Err(error);
    }
    outcome.map_err(failed)
}

/// Free the files of versions nothing uses any more. Flatpak does not do this
/// itself after an update that was downloaded earlier.
pub fn free_old_versions() -> Result<(), FlatpakError> {
    user_installation()?
        .prune_local_repo(NOT_CANCELLABLE)
        .map_err(|error| FlatpakError::new("cleanup_failed", error.to_string()))
}

fn new_transaction() -> Result<libflatpak::Transaction, FlatpakError> {
    let transaction = libflatpak::Transaction::for_installation(&user_installation()?, NOT_CANCELLABLE)
        .map_err(|error| FlatpakError::new("transaction_failed", error.to_string()))?;
    transaction.set_no_interaction(true);
    transaction.set_disable_prune(true);
    Ok(transaction)
}

fn classify(
    app: &FlatpakRef,
    origin: &str,
    operations: &[libflatpak::TransactionOperation],
) -> Result<Option<ResolvedUpdate>, FlatpakError> {
    let unexpected = |reference: &str| {
        FlatpakError::new(
            "unexpected_operation",
            format!("Flatpak would also change {reference}, which is not part of this app"),
        )
    };
    let mut update = ResolvedUpdate {
        commit: String::new(),
        steps: Vec::new(),
        left_alone: Vec::new(),
        added_permissions: Vec::new(),
        removed_permissions: Vec::new(),
        download_size: 0,
        installed_size: 0,
    };
    for operation in operations {
        let reference = operation.get_ref().map(|name| name.to_string()).unwrap_or_default();
        let parsed = FlatpakRef::parse(&reference)?;
        let install = match operation.operation_type() {
            Kind::Update if removed_with(app, &reference) => false,
            Kind::Update if parsed.runtime => {
                update.left_alone.push(reference);
                continue;
            }
            Kind::Install if parsed.runtime => true,
            _ => return Err(unexpected(&reference)),
        };
        if operation.remote().as_deref() != Some(origin) {
            return Err(FlatpakError::new(
                "unexpected_remote",
                format!("{reference} would come from another remote"),
            ));
        }
        let commit = operation.commit().map(|commit| commit.to_string()).unwrap_or_default();
        if commit.is_empty() {
            return Err(FlatpakError::new(
                "update_unresolved",
                format!("no commit for {reference}"),
            ));
        }
        if parsed == *app {
            update.commit.clone_from(&commit);
            let (Some(before), Some(after)) = (operation.old_metadata(), operation.metadata()) else {
                return Err(FlatpakError::new(
                    "update_unresolved",
                    "the app's permissions are unknown",
                ));
            };
            let (before, after) = (permissions(&before), permissions(&after));
            update.added_permissions = after.difference(&before).cloned().collect();
            update.removed_permissions = before.difference(&after).cloned().collect();
        }
        update.download_size += operation.download_size();
        update.installed_size += operation.installed_size();
        update.steps.push(UpdateStep {
            install,
            reference,
            commit,
            subpaths: operation.subpaths().iter().map(|path| path.to_string()).collect(),
        });
    }
    Ok((!update.commit.is_empty()).then_some(update))
}

/// Every permission in an app's metadata, one entry per granted value.
fn permissions(metadata: &libflatpak::glib::KeyFile) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for group in metadata.groups().iter().map(|group| group.to_string()) {
        let policy = group.ends_with("Policy") || group.starts_with("Policy ");
        if group != "Context" && !policy {
            continue;
        }
        let Ok(keys) = metadata.keys(&group) else { continue };
        for key in keys.iter() {
            let value = metadata.value(&group, key).unwrap_or_default();
            for value in value.split(';').filter(|value| !value.is_empty()) {
                found.insert(if policy {
                    format!("{group}: {key} ({value})")
                } else {
                    format!("{key}: {value}")
                });
            }
        }
    }
    found
}
