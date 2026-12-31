use super::*;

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
pub(super) fn flatpak_ownership(reference: &str) -> String {
    sha256_hex(format!("flatpak\0user\0{reference}"))
}

#[cfg(feature = "flatpak")]
pub(super) async fn plan_flatpak_removal(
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
    let crate::services::library::Locator::Flatpak { reference, .. } = &receipt.locator else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the receipt has no user Flatpak locator",
        ));
    };
    let seen = outside::observe_record(&receipt).await;
    let pin = outside::pin_of(&receipt.locator, &seen)?;
    if crate::services::packages::flatpak::running(reference)
        .map_err(|error| PlanFailure::new(error.code, error.message))?
    {
        return Err(PlanFailure::new(
            "in_use",
            "this Flatpak application is running; close it before removing",
        ));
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
        location_label: format!("apps/{}/", installation.public_key),
        retained_data_label: "Flatpak application data and other refs are kept".to_owned(),
        exports: Vec::new(),
        observed_pin: Some(pin),
        required_acknowledgements: Vec::new(),
        effects: vec![
            "Remove exactly this user Flatpak app and its own extensions, such as translations".to_owned(),
            "Keep the shared runtime, other branches and user data".to_owned(),
            "Leave system Flatpak installations untouched".to_owned(),
        ],
        warnings: vec![
            "Only the user installation is changed. No system scope, global cleanup or dependency sweep runs."
                .to_owned(),
        ],
    })
}

#[cfg(feature = "flatpak")]
pub(super) async fn apply_flatpak_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    use crate::services::packages::flatpak;
    crate::services::library::ensure_private_dir(&paths.retired)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    let _lock = outside::change_lock(paths, &plan.installation_key)?;
    let installation = outside::load_unchanged(&plan.installation_key, plan.revision).await?;
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| outside::known("invalid_receipt"))?;
    let crate::services::library::Locator::Flatpak { reference, .. } = &receipt.locator else {
        return Err(outside::known("invalid_locator"));
    };
    outside::require_reviewed(plan, &receipt).await?;
    if flatpak::running(reference).map_err(|error| Failure::Known(error.code.to_owned()))? {
        return Err(Failure::Known("in_use".to_owned()));
    }
    outside::begin_removing(&installation).await?;
    if let Err(error) = flatpak::remove(reference) {
        outside::undo_removing(&installation).await;
        return Err(Failure::Known(error.code.to_owned()));
    }
    let app_dir = paths.app_dir(&installation.public_key);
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
pub(super) async fn complete_flatpak_remove(paths: &DesktopPaths, plan: &RemovePlan) -> Result<(), Failure> {
    let installation = outside::load_row(&plan.installation_key).await?;
    if installation.state == "removed" {
        return Ok(());
    }
    if installation.state != "removing" {
        return Err(Failure::Known("not_removing".to_owned()));
    }
    let retired = paths.retired.join(&plan.operation_key);
    if retired.exists() {
        fs::remove_dir_all(&retired).map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    }
    outside::keep_unknown_files(paths, &plan.installation_key)
        .map_err(|error| Failure::Unknown(format!("cleanup:{error}")))?;
    outside::mark_removed(&plan.installation_key).await
}

#[cfg(feature = "flatpak")]
pub(super) async fn apply_flatpak_install(paths: &DesktopPaths, plan: &FlatpakInstallPlan) -> Result<(), Failure> {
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
        version: flatpak_version(&plan.commit),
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
            version: flatpak_version(&installed.commit),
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
pub(super) async fn observe_flatpak_install(plan: &FlatpakInstallPlan) -> Observation {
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
pub(super) async fn complete_flatpak_install(paths: &DesktopPaths, plan: &FlatpakInstallPlan) -> Result<(), Failure> {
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
                    version: flatpak_version(&plan.commit),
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

/// Flatpak apps have no version number, so the start of the commit stands in for it.
pub(crate) fn flatpak_version(commit: &str) -> String {
    commit.chars().take(12).collect()
}

/// What an update check found for one Flatpak app.
#[cfg(feature = "flatpak")]
pub(crate) enum FlatpakUpdate {
    Current,
    Available(String),
    /// The app cannot be updated until something else is settled.
    Blocked(&'static str),
    /// No answer this time. What was known before still counts.
    Failed(&'static str),
}

/// Compare one app with its own remote. Reads signed metadata only.
#[cfg(feature = "flatpak")]
pub(crate) async fn check_flatpak_update(installation: &Installation) -> FlatpakUpdate {
    use crate::services::packages::flatpak;
    let Some(receipt) = parse_stored_receipt(installation) else {
        return FlatpakUpdate::Blocked("invalid_receipt");
    };
    let crate::services::library::Locator::Flatpak {
        reference,
        origin,
        commit,
        ..
    } = &receipt.locator
    else {
        return FlatpakUpdate::Blocked("invalid_locator");
    };
    match outside::observe_record(&receipt).await {
        Observed::Exact => {}
        Observed::Unavailable(code) => return FlatpakUpdate::Failed(code),
        _ => return FlatpakUpdate::Blocked("check_app_first"),
    }
    if let Err(error) = flatpak::require_update_remote(origin) {
        return match error.code {
            "unknown_remote" | "remote_disabled" | "unsigned_remote" => FlatpakUpdate::Blocked(error.code),
            code => FlatpakUpdate::Failed(code),
        };
    }
    match flatpak::remote_commit(origin, reference) {
        Ok(offered) if offered == *commit => FlatpakUpdate::Current,
        Ok(offered) => FlatpakUpdate::Available(offered),
        Err(error) => FlatpakUpdate::Failed(error.code),
    }
}

#[cfg(feature = "flatpak")]
pub(super) mod update {
    use super::*;
    use crate::services::library::Locator;
    use crate::services::packages::flatpak::{self, ResolvedUpdate, UpdateStage};
    use crate::services::update_operation::{UpdateDetails, UpdateObservation, UpdatePlan, UpdateRequest, UpdatedCopy};

    const ACK_PERMISSIONS: &str = "new_permissions";

    struct Bound {
        receipt: Receipt,
        reference: String,
        origin: String,
        commit: String,
    }

    fn known(error: flatpak::FlatpakError) -> Failure {
        Failure::Known(error.code.to_owned())
    }

    fn bound(receipt: Receipt) -> Result<Bound, Failure> {
        let Locator::Flatpak {
            reference,
            origin,
            commit,
            ..
        } = receipt.locator.clone()
        else {
            return Err(outside::known("invalid_locator"));
        };
        Ok(Bound {
            receipt,
            reference,
            origin,
            commit,
        })
    }

    async fn load(plan: &UpdatePlan) -> Result<Bound, Failure> {
        let installation = outside::load_row(&plan.installation_key).await?;
        bound(parse_stored_receipt(&installation).ok_or_else(|| outside::known("invalid_receipt"))?)
    }

    fn details(update: &ResolvedUpdate) -> UpdateDetails {
        let permission =
            |verb: &str, names: &[String]| names.iter().map(|name| format!("{verb}: {name}")).collect::<Vec<_>>();
        UpdateDetails {
            permission_changes: [
                permission("Adds", &update.added_permissions),
                permission("Removes", &update.removed_permissions),
            ]
            .concat(),
            dependency_changes: update
                .steps
                .iter()
                .filter(|step| !step.reference.starts_with("app/"))
                .map(|step| {
                    let verb = if step.install { "Adds" } else { "Updates" };
                    format!("{verb}: {} ({})", step.reference, flatpak_version(&step.commit))
                })
                .collect(),
            file: None,
            identity: None,
            download_bytes: Some(update.download_size),
            disk_bytes: Some(update.installed_size),
            required_acknowledgements: if update.added_permissions.is_empty() {
                Vec::new()
            } else {
                vec![ACK_PERMISSIONS.to_owned()]
            },
            warnings: update
                .left_alone
                .iter()
                .map(|name| format!("{name} also has a new version. Other apps may use it, so it is not changed."))
                .collect(),
        }
    }

    fn require_closed(reference: &str) -> Result<(), Failure> {
        if flatpak::running(reference).map_err(known)? {
            return Err(outside::known("in_use"));
        }
        Ok(())
    }

    /// The update must still be the one the user reviewed.
    fn reviewed(app: &Bound, plan: &UpdatePlan) -> Result<ResolvedUpdate, Failure> {
        require_closed(&app.reference)?;
        let update = flatpak::resolve_update(&app.origin, &app.reference)
            .map_err(known)?
            .ok_or_else(|| outside::known("candidate_changed"))?;
        let now = details(&update);
        if update.commit != plan.candidate_pin
            || now.permission_changes != plan.details.permission_changes
            || now.dependency_changes != plan.details.dependency_changes
        {
            return Err(outside::known("candidate_changed"));
        }
        Ok(update)
    }

    pub(in crate::services::installations) async fn plan(request: &UpdateRequest) -> Result<UpdateDetails, Failure> {
        let app = bound(request.receipt.clone())?;
        if outside::observe_record(&app.receipt).await != Observed::Exact {
            return Err(outside::known("check_app_first"));
        }
        require_closed(&app.reference)?;
        let update = flatpak::resolve_update(&app.origin, &app.reference)
            .map_err(known)?
            .filter(|update| {
                let checked = request.candidate.as_ref();
                Some(&update.commit) == checked.and_then(|row| row.artifact_pin.as_ref())
            })
            .ok_or_else(|| outside::known("candidate_changed"))?;
        Ok(details(&update))
    }

    pub(in crate::services::installations) async fn prepare(plan: &UpdatePlan) -> Result<(), Failure> {
        let app = load(plan).await?;
        let update = reviewed(&app, plan)?;
        flatpak::run_update(&app.origin, &update, UpdateStage::Download).map_err(known)
    }

    pub(in crate::services::installations) async fn apply(plan: &UpdatePlan) -> Result<(), Failure> {
        let app = load(plan).await?;
        let update = reviewed(&app, plan)?;
        // Another tool may have updated the app while it was resolved.
        if outside::observe_record(&app.receipt).await != Observed::Exact {
            return Err(outside::known("changed"));
        }
        pause("AIO_S29_PAUSE_BEFORE_SWITCH_MS");
        flatpak::run_update(&app.origin, &update, UpdateStage::Switch).map_err(known)?;
        pause("AIO_S29_PAUSE_AFTER_SWITCH_MS");
        Ok(())
    }

    pub(in crate::services::installations) async fn observe(plan: &UpdatePlan) -> UpdateObservation {
        let app = match load(plan).await {
            Ok(app) => app,
            Err(_) => return UpdateObservation::Unavailable("invalid_receipt"),
        };
        match flatpak::observe(&app.reference) {
            Err(error) => UpdateObservation::Unavailable(error.code),
            Ok(None) => UpdateObservation::Changed("missing_ref"),
            Ok(Some(found)) if found.origin != app.origin => UpdateObservation::Changed("different_origin"),
            Ok(Some(found)) if found.commit == plan.candidate_pin => UpdateObservation::New(UpdatedCopy {
                locator: Locator::Flatpak {
                    scope: "user".to_owned(),
                    reference: app.reference,
                    origin: app.origin,
                    commit: found.commit,
                },
                inventory_digest: app.receipt.inventory_digest,
                exports: app.receipt.exports,
            }),
            Ok(Some(found)) if found.commit == app.commit => UpdateObservation::Old,
            Ok(Some(_)) => UpdateObservation::Changed("changed_outside"),
        }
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
}
