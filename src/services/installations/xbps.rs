use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XbpsInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub target_id: String,
    pub target_revision: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub package_name: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub metadata_trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<crate::services::packages::xbps::XbpsTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct XbpsSourceConfig {
    pub(super) profile: String,
    pub(super) base_url: String,
    pub(super) release: String,
    pub(super) architectures: Vec<String>,
    pub(super) key_id: String,
    pub(super) public_key: String,
    pub(super) fingerprint: String,
    pub(super) endpoint_key: String,
    pub(super) cache_key: String,
    pub(super) config_json: String,
    pub(super) verification_json: String,
    pub(super) repodata: String,
    pub(super) key_path: String,
    pub(super) trust: String,
    pub(super) metadata_trust: String,
    pub(super) source_key: String,
    pub(super) source_revision: i64,
}

pub(super) async fn xbps_source(intent: &Intent) -> Result<Option<XbpsSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Void source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Void source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Void source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::xbps_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(XbpsSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        release: normalized.release,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        repodata: normalized.repodata,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

pub(super) async fn xbps_offer_snapshot(intent: &Intent) -> Result<Option<String>, PlanFailure> {
    let Some(offer_key) = intent.offer_key.as_deref() else {
        return Ok(None);
    };
    let metadata: Option<String> =
        laravel::db::query!("SELECT metadata_json FROM offers WHERE offer_key = {offer_key} LIMIT 1")
            .select()
            .await
            .map_err(database_failure)?
            .first()
            .and_then(|row| row.try_get("metadata_json").ok());
    let metadata: serde_json::Value = metadata
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(|| PlanFailure::new("invalid_offer", "the Void offer metadata is missing"))?;
    Ok(metadata
        .get("snapshot_digest")
        .and_then(|value| value.as_str())
        .map(str::to_owned))
}

pub(super) fn prepare_xbps_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    package: &crate::services::packages::xbps::XbpsPackage,
    source: Option<&XbpsSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::xbps;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let filename = format!("{}-{}.{}.xbps", package.name, package.version, package.arch);
    let target = root.join(&filename);
    link_or_copy(&staged, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let signature = paths.staging_root(intake_key).join("input.sig2");
    if signature.exists() {
        let target = root.join(format!("{filename}.sig2"));
        link_or_copy(&signature, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    }
    if let Some(source) = source {
        let normalized = xbps::NormalizedXbpsSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            release: source.release.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repodata: source.repodata.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        xbps::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        xbps::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    }
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_xbps_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<XbpsInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, xbps};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Void package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package = blocking_plan(move || {
        xbps::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    let profile = guest::void_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Void glibc target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = xbps_source(intent).await?;
    let snapshot_digest = if let Some(source) = source.as_ref() {
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        let signature = fs::read(paths.staging_root(&intake_key).join("input.sig2"))
            .map_err(|_| PlanFailure::new("signature_missing", "the Void package signature is missing"))?;
        xbps::verify_package_signature(&source.public_key, &bytes, &signature)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        xbps_offer_snapshot(intent).await?
    } else {
        None
    };
    let (_, mounts) = prepare_xbps_mounts(paths, &intake_key, &package, source.as_ref())?;
    let local_path = source.is_none().then(|| {
        format!(
            "/home/ubuntu/aio/{}-{}.{}.xbps",
            package.name, package.version, package.arch
        )
    });
    let normalized = source.as_ref().map(|source| xbps::NormalizedXbpsSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repodata: source.repodata.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    let plan = Box::pin(xbps::resolve_transaction(&xbps::XbpsResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        expected_snapshot: snapshot_digest.as_deref(),
        package: &package.name,
        version: &package.full_version(),
        local_path: local_path.as_deref(),
        local_conflicts: &package.conflicts,
    }))
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the XBPS resolver requested a non-install action",
        ));
    }
    let (entry_id, executable, display_name) = package
        .desktop_entry
        .clone()
        .zip(package.entry_command.clone())
        .map(|(entry, command)| {
            let executable = if command[0].starts_with('/') {
                command[0].clone()
            } else {
                package
                    .files
                    .iter()
                    .find(|path| path.ends_with(&format!("/{}", command[0])))
                    .cloned()
                    .unwrap_or_else(|| format!("/usr/bin/{}", command[0]))
            };
            let mut command = command;
            command[0] = executable.clone();
            (
                entry,
                command,
                package.display_name.clone().unwrap_or_else(|| package.name.clone()),
            )
        })
        .or_else(|| {
            package
                .files
                .iter()
                .find(|path| *path == &format!("/usr/bin/{}", package.name))
                .map(|path| (path.clone(), vec![path.clone()], package.name.clone()))
        })
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
        .unwrap_or_else(|| "Local Void package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| xbps::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| xbps::METADATA_PINNED.to_owned());
    let target_id = xbps::target_id();
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(XbpsInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: xbps::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        package_name: package.package_name(),
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.compressed_size,
        trust,
        metadata_trust,
        source_key: source.as_ref().map(|source| source.source_key.clone()),
        source_revision: source.as_ref().map(|source| source.source_revision),
        offer_key: intent.offer_key.clone(),
        offer_generation: intent.generation.clone(),
        declared_dependencies: package.depends.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size,
        entry_id,
        executable,
        runtime_reference: profile.test_image_reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        snapshot: if snapshot_digest.is_empty() {
            "local".to_owned()
        } else {
            snapshot_digest[..16].to_owned()
        },
        snapshot_digest,
        effects: vec![
            "Verify the pinned Void repodata SHA-256 and package signature".to_owned(),
            "Resolve and apply the exact XBPS transaction inside the glibc guest".to_owned(),
            "Read the installed XBPS database and file ownership back before publishing".to_owned(),
        ],
        warnings: vec![
            "Void packages run only inside the pinned glibc guest, never on the host.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

pub async fn apply_xbps_install(paths: &DesktopPaths, plan: &XbpsInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{guest, xbps};
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    if !guest::runtime_image_matches(profile, &plan.runtime_digest).await {
        return Err(Failure::Known("runtime_changed".to_owned()));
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
    let source = xbps_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if let (Some(source_key), Some(generation)) = (&plan.source_key, &plan.offer_generation) {
        let current = crate::models::Source::query()
            .filter(crate::models::Source::public_key.eq(source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        if current.and_then(|source| source.active_generation).as_deref() != Some(generation.as_str()) {
            return Err(Failure::Known("stale".to_owned()));
        }
    }
    let normalized = source.as_ref().map(|source| xbps::NormalizedXbpsSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repodata: source.repodata.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    if plan.source_key.is_some() {
        let expected = xbps_offer_snapshot(&Intent {
            offer_key: plan.offer_key.clone(),
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if expected.as_deref() != Some(plan.snapshot_digest.as_str()) {
            return Err(Failure::Known("stale_repodata".to_owned()));
        }
    }
    let inspect_path = paths.staging_root(&plan.intake_key).join("input");
    let package = blocking_plan(move || {
        xbps::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let (_, mounts) = prepare_xbps_mounts(paths, &plan.intake_key, &package, source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            xbps::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            xbps::ownership_slot(&plan.native_id, &plan.arch),
            plan.version
        )),
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.target_id.clone(),
        display_name: plan.display_name.clone(),
        state: "pending".to_owned(),
        revision: 1,
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        origin_json,
        artifact_pin: plan.source_sha256.clone(),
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
    let installed = xbps::install_transaction(&xbps::XbpsApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan
            .source_key
            .is_none()
            .then(|| {
                format!(
                    "/home/ubuntu/aio/{}-{}.{}.xbps",
                    plan.native_id, plan.version, plan.arch
                )
            })
            .as_deref(),
        targets: &plan.resolved,
        expected_snapshot: (!plan.snapshot_digest.is_empty()).then_some(plan.snapshot_digest.as_str()),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match xbps::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_xbps_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn publish_xbps_install(
    paths: &DesktopPaths,
    plan: &XbpsInstallPlan,
    profile: &crate::services::packages::guest::GuestProfile,
    image_id: &str,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: plan.installation_key.clone(),
        operation_key: plan.operation_key.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: plan.profile.clone(),
        identity: ReceiptIdentity {
            native_id: plan.native_id.clone(),
            version: plan.version.clone(),
            arch: plan.arch.clone(),
            channel: plan.target_id.clone(),
        },
        origin: ReceiptOrigin {
            kind: if plan.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: plan.source_label.clone(),
            source_key: plan.source_key.clone(),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("xbps:{}-{}-{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: None,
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
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json}, \
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP, \
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {installation_key} AND state = 'pending'"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("publication_conflict".to_owned()));
    }
    Ok(())
}

pub async fn complete_xbps_install(paths: &DesktopPaths, plan: &XbpsInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation_key = plan.installation_key.clone();
    let Some(installation) = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
    else {
        return Err(Failure::Known("unknown_installation".to_owned()));
    };
    if matches!(installation.state.as_str(), "installed" | "removed") {
        return Ok(());
    }
    if installation.state != "pending" {
        return Err(Failure::Known("not_pending".to_owned()));
    }
    let profile = guest::profile_by_id(&plan.profile).ok_or_else(|| Failure::Known("profile_changed".to_owned()))?;
    let tag = guest::image_tag(&installation_key, 1).map_err(|error| Failure::Known(error.code.to_owned()))?;
    let labels = guest::labels_for(profile, &plan.operation_key, &installation_key, "installed");
    let image = guest::verify_image_labels(&tag, &labels)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let observed = crate::services::packages::xbps::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_xbps_install(paths, plan, profile, &image.id).await
}

pub async fn observe_xbps_install(plan: &XbpsInstallPlan) -> Observation {
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Receipt>(json).ok())
    else {
        return Observation::Different;
    };
    let crate::services::library::Locator::Guest { image_id, .. } = receipt.locator else {
        return Observation::Different;
    };
    match crate::services::packages::xbps::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let profile = crate::services::packages::guest::profile_by_id(&plan.profile);
            let arch_matches = observed.arch == plan.arch
                || (plan.arch == "noarch" && profile.is_some_and(|profile| observed.arch == profile.guest_arch));
            if observed.version == plan.version && arch_matches {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}
