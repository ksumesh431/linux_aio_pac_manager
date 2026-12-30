use super::*;

pub(super) fn link_or_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        return Ok(());
    }
    match fs::hard_link(source, target) {
        Ok(()) => Ok(()),
        Err(_) => fs::copy(source, target).map(|_| ()),
    }
}

pub(super) fn prepare_native_payload(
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

pub(super) fn authorization_marker(paths: &DesktopPaths, operation_key: &str) -> PathBuf {
    crate::services::operation_log::marker_path(&paths.data_dir, operation_key)
        .unwrap_or_else(|| paths.data_dir.join(format!("operation-logs/{operation_key}.auth")))
}

pub(super) fn watch_authorization(
    operation_key: String,
    marker: PathBuf,
    phase: &'static str,
) -> tokio::task::JoinHandle<()> {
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
pub(super) async fn apply_native_install(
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
    // A record left over from a package that was removed outside must not block this install.
    if host::query(manager, native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
        .is_none()
    {
        outside::close_other_records(paths, native_id, arch, installation_key).await?;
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
        ownership_key: outside::native_ownership(native_id, arch, version),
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
    match host::query(manager, native_id).await {
        Ok(Some(observed)) if observed.version == version && observed.arch == arch => {}
        Ok(_) => {
            // The host ran the install, but this is not the reviewed package.
            close_reservation(installation_key).await;
            return Err(Failure::Known("identity_changed".to_owned()));
        }
        // The install finished; reconcile reads the database again later.
        Err(error) => return Err(Failure::Unknown(error.code.to_owned())),
    }
    let entry = native_entry(manager, installation_key, native_id, entry_id, executable).await?;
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
        &entry,
    )
    .await
}

/// The app a freshly installed host package opens. A package without one still
/// gets a record, so the user can remove it here.
pub(super) struct PublishedEntry {
    pub(super) entry_id: String,
    pub(super) executable: Vec<String>,
    pub(super) problem: Option<&'static str>,
}

pub(super) async fn native_entry(
    manager: &crate::services::packages::host::HostManager,
    installation_key: &str,
    native_id: &str,
    planned_entry: &str,
    planned_executable: &[String],
) -> Result<PublishedEntry, Failure> {
    let (entry_id, executable, problem) =
        match crate::services::packages::host::discover_entry(manager, native_id).await {
            Ok(entry) => {
                if let Some(display_name) = entry.display_name {
                    let installation_key = installation_key.to_owned();
                    let _ = db::query!(
                        "UPDATE installations SET display_name = {display_name}, updated_at = CURRENT_TIMESTAMP
                         WHERE public_key = {installation_key}"
                    )
                    .update()
                    .await;
                }
                (entry.entry_id, entry.executable, None)
            }
            Err(error) if error.code != "no_entrypoint" => return Err(Failure::Unknown(error.code.to_owned())),
            Err(_) if planned_entry.is_empty() || planned_executable.is_empty() => {
                let expected = format!("/usr/bin/{native_id}");
                (expected.clone(), vec![expected], Some("no_entrypoint"))
            }
            Err(_) => (planned_entry.to_owned(), planned_executable.to_vec(), None),
        };
    Ok(PublishedEntry {
        entry_id,
        executable,
        problem,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn publish_native_install(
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
    entry: &PublishedEntry,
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
            entry_id: outside::native_entry_id(&entry.entry_id),
            executable: entry.executable.clone(),
        },
        exports: Vec::new(),
    };
    outside::close_other_records(paths, native_id, arch, installation_key).await?;
    // The package is already installed, so a storage failure must be reconciled, not forgotten.
    let app_dir = paths.app_dir(installation_key);
    crate::services::library::replace_receipt_in(&app_dir, &receipt)
        .map_err(|error| Failure::Unknown(format!("receipt:{error}")))?;
    let bytes = crate::services::library::receipt_bytes(&receipt)
        .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    let digest = sha256_hex(&bytes);
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
    let installation_key = installation_key.to_owned();
    let problem = entry.problem;
    let state = if problem.is_some() { "needs_repair" } else { "installed" };
    let updated = db::query!(
        "UPDATE installations SET state = {state}, revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = {problem}, updated_at = CURRENT_TIMESTAMP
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn complete_native_install(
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
    if matches!(installation.state.as_str(), "installed" | "needs_repair" | "removed") {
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
        Ok(_) => {
            close_reservation(installation_key).await;
            return Err(Failure::Known("not_installed".to_owned()));
        }
        Err(error) => return Err(Failure::Unknown(error.code.to_owned())),
    }
    let entry = native_entry(&manager, installation_key, native_id, entry_id, executable).await?;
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
        &entry,
    )
    .await
}

pub(super) async fn observe_native_install(
    installation_key: &str,
    native_id: &str,
    version: &str,
    arch: &str,
) -> Observation {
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

pub(super) async fn plan_native_removal(
    installation: &Installation,
    operation_key: &str,
    mode: &str,
) -> Result<RemovePlan, PlanFailure> {
    if mode != "remove" {
        return Err(PlanFailure::new("invalid_mode", "this removal mode is not available"));
    }
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    let receipt = parse_stored_receipt(installation)
        .ok_or_else(|| PlanFailure::new("invalid_receipt", "the stored receipt is missing"))?;
    let crate::services::library::Locator::Native { manager, package, .. } = &receipt.locator else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a native package",
        ));
    };
    let seen = outside::observe_record(&receipt).await;
    let pin = outside::pin_of(&receipt.locator, &seen)?;
    Ok(RemovePlan {
        installation_key: installation.public_key.clone(),
        operation_key: operation_key.to_owned(),
        mode: mode.to_owned(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        version: pin.clone(),
        location_label: format!("Host {manager} package · {package}"),
        retained_data_label: "User data and configuration are kept".to_owned(),
        exports: Vec::new(),
        observed_pin: Some(pin),
        required_acknowledgements: Vec::new(),
        effects: vec![
            format!("Remove {package} with the host {manager} package manager"),
            "Remove the manager's installation record".to_owned(),
        ],
        warnings: vec![
            "This modifies host system packages and may affect other applications.".to_owned(),
            "Dependencies installed for it may remain.".to_owned(),
        ],
    })
}

pub(super) async fn apply_native_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let installation = outside::load_row(&plan.installation_key).await?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.revision != plan.revision {
        return Err(outside::known("changed"));
    }
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| outside::known("invalid_receipt"))?;
    let crate::services::library::Locator::Native { package, .. } = &receipt.locator else {
        return Err(outside::known("invalid_locator"));
    };
    outside::require_reviewed(plan, &receipt).await?;
    let host_manager = host::detect().ok_or_else(|| outside::known("host_manager_unavailable"))?;
    outside::begin_removing(&installation).await?;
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
        outside::undo_removing(&installation).await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    Ok(())
}

/// Runs only after the package manager reported the package absent.
pub(super) async fn complete_native_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    let installation = outside::load_row(&plan.installation_key).await?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(outside::known("not_removing"));
    }
    outside::keep_unknown_files(paths, &plan.installation_key)
        .map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    outside::mark_removed(&plan.installation_key).await
}
