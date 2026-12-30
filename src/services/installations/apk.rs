use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkInstallPlan {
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
    pub resolved: Vec<crate::services::packages::apk::ApkTarget>,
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
pub(super) struct ApkSourceConfig {
    pub(super) profile: String,
    pub(super) base_url: String,
    pub(super) branch: String,
    pub(super) component: String,
    pub(super) architectures: Vec<String>,
    pub(super) key_id: String,
    pub(super) public_key: String,
    pub(super) repositories: String,
    pub(super) fingerprint: String,
    pub(super) endpoint_key: String,
    pub(super) cache_key: String,
    pub(super) config_json: String,
    pub(super) verification_json: String,
    pub(super) key_path: String,
    pub(super) trust: String,
    pub(super) metadata_trust: String,
    pub(super) source_key: String,
    pub(super) source_revision: i64,
}

pub(super) async fn apk_source(intent: &Intent) -> Result<Option<ApkSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Alpine source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Alpine source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Alpine source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::apk_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(ApkSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        branch: normalized.branch,
        component: normalized.component,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        repositories: normalized.repositories,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

pub(super) fn prepare_apk_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&ApkSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::apk;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.apk");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        let normalized = apk::NormalizedApkSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            branch: source.branch.clone(),
            component: source.component.clone(),
            repo_id: source.component.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repositories: source.repositories.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        apk::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        apk::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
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

pub async fn plan_apk_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<ApkInstallPlan, PlanFailure> {
    use crate::services::packages::{apk, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Alpine package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package =
        blocking_plan(move || apk::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message)))
            .await?;
    if let Some(expected) = intent.source_sha256.as_deref()
        && expected != package.sha256
    {
        return Err(PlanFailure::new(
            "artifact_changed",
            "the staged package digest changed",
        ));
    }
    let profile = guest::alpine_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Alpine target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = apk_source(intent).await?;
    let (snapshot, offers) = if let Some(source) = source.as_ref() {
        let normalized = apk::NormalizedApkSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            branch: source.branch.clone(),
            component: source.component.clone(),
            repo_id: source.component.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repositories: source.repositories.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        let snapshot = apk::fetch_snapshot(&normalized)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.full_version() == package.full_version())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_snapshot",
                    "the reviewed Alpine package is no longer in the signed index",
                )
            })?;
        let arch_matches = offer.arch == package.arch || (package.arch == "noarch" && offer.arch == profile.guest_arch);
        if !arch_matches || !apk::checksum_matches(&offer.checksum, &std::fs::read(&staged).unwrap_or_default()) {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the reviewed Alpine package no longer matches the signed index",
            ));
        }
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        apk::verify_package_with_key(&source.public_key, &bytes, &source.key_id)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        (Some(snapshot), true)
    } else {
        (None, false)
    };
    let (_, mounts) = prepare_apk_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = (!offers).then_some("/home/ubuntu/aio/payload.apk");
    let normalized = source.as_ref().map(|source| apk::NormalizedApkSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        branch: source.branch.clone(),
        component: source.component.clone(),
        repo_id: source.component.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repositories: source.repositories.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    let snapshot_digest = snapshot.as_ref().map(|snapshot| snapshot.digest.clone());
    let plan = apk::resolve_transaction(&apk::ApkResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        offers: snapshot
            .as_ref()
            .map(|snapshot| snapshot.offers.as_slice())
            .unwrap_or_default(),
        expected_snapshot: snapshot_digest.as_deref(),
        package: &package.name,
        version: &package.full_version(),
        local_path,
        local_conflicts: &package.conflicts,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the Alpine resolver requested a non-install action",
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
        .unwrap_or_else(|| "Local Alpine package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| apk::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| apk::METADATA_SIGNED.to_owned());
    let target_id = apk::target_id();
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(ApkInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: apk::target_revision(),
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
            "Verify the signed Alpine index and exact package checksum".to_owned(),
            "Resolve and apply the exact apk transaction inside the musl guest".to_owned(),
            "Read the installed apk database and file ownership back before publishing".to_owned(),
        ],
        warnings: vec![
            "Alpine packages are musl binaries and never run on the glibc host.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

pub async fn apply_apk_install(paths: &DesktopPaths, plan: &ApkInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{apk, guest};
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
    let source = apk_source(&Intent {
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
    let normalized = source.as_ref().map(|source| apk::NormalizedApkSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        branch: source.branch.clone(),
        component: source.component.clone(),
        repo_id: source.component.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repositories: source.repositories.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
    });
    if let Some(normalized) = normalized.as_ref() {
        let snapshot = apk::fetch_snapshot(normalized)
            .await
            .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if snapshot.digest != plan.snapshot_digest {
            return Err(Failure::Known("stale_snapshot".to_owned()));
        }
    }
    let (_, mounts) = prepare_apk_mounts(paths, &plan.intake_key, source.as_ref())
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
            apk::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            apk::ownership_slot(&plan.native_id, &plan.arch),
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
    let installed = apk::install_transaction(&apk::ApkApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan.source_key.is_none().then_some("/home/ubuntu/aio/payload.apk"),
        targets: &plan.resolved,
        expected_snapshot: plan.source_key.is_some().then_some(plan.snapshot_digest.as_str()),
        expected_checksum: &plan.source_sha256,
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match apk::observe_image(&image.id, &plan.native_id).await {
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
    publish_apk_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn publish_apk_install(
    paths: &DesktopPaths,
    plan: &ApkInstallPlan,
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
            package_identity: format!("apk:{}-{}-{}", plan.native_id, plan.version, plan.arch),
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

pub async fn complete_apk_install(paths: &DesktopPaths, plan: &ApkInstallPlan) -> Result<(), Failure> {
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
    let observed = crate::services::packages::apk::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let arch_matches = observed.arch == plan.arch || (plan.arch == "noarch" && observed.arch == profile.guest_arch);
    if observed.version != plan.version || !arch_matches {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_apk_install(paths, plan, profile, &image.id).await
}

pub async fn observe_apk_install(plan: &ApkInstallPlan) -> Observation {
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
    match crate::services::packages::apk::observe_image(&image_id, &plan.native_id).await {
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
