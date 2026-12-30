use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackInstallPlan {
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
    pub build: String,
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
    pub scripts: Vec<crate::services::packages::slackware::SlackScript>,
    pub interpreter: Option<String>,
    pub files: Vec<String>,
    pub resolved: Vec<crate::services::packages::slackware::SlackTarget>,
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
pub(super) struct SlackSourceConfig {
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
    pub(super) checksums: String,
    pub(super) packages: String,
    pub(super) key_path: String,
    pub(super) trust: String,
    pub(super) metadata_trust: String,
    pub(super) source_key: String,
    pub(super) source_revision: i64,
}

pub(super) async fn slackware_source(intent: &Intent) -> Result<Option<SlackSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Slackware source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Slackware source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Slackware source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::definition_from_row(&source);
    let normalized = crate::services::sources::slackware_definition(
        &crate::services::sources::normalize(&definition)
            .map_err(|error| PlanFailure::new(error.code, error.message))?,
    );
    Ok(Some(SlackSourceConfig {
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
        checksums: normalized.checksums,
        packages: normalized.packages,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key: source.public_key,
        source_revision: source.revision,
    }))
}

pub(super) fn prepare_slackware_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    basename: &str,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::slackware;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let target = root.join(basename);
    link_or_copy(&staged, &target).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    slackware::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
    Ok((
        root,
        vec![crate::services::packages::guest::InstallerMount {
            source: paths.staging_root(intake_key).join("guest"),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        }],
    ))
}

pub async fn plan_slackware_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<SlackInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, slackware};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Slackware package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let package_name = intent
        .source_name
        .clone()
        .filter(|name| name.ends_with(".tgz") || name.ends_with(".txz"))
        .ok_or_else(|| PlanFailure::new("invalid_name", "the Slackware package basename is missing"))?;
    let inspect_path = staged.clone();
    let inspect_name = package_name.clone();
    let package = blocking_plan(move || {
        slackware::inspect_named(&inspect_path, &inspect_name)
            .map_err(|error| PlanFailure::new(error.code, error.message))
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
    let profile = guest::slackware_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Slackware64 target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    slackware::check_base_requirements(&runtime.id, &package)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    slackware::check_base_files(&runtime.id, &package)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = slackware_source(intent).await?;
    let mut snapshot_digest = None;
    if let Some(source) = source.as_ref() {
        let normalized = slackware::NormalizedSlackwareSource {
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
            checksums: source.checksums.clone(),
            packages: source.packages.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
        };
        let snapshot = Box::pin(slackware::fetch_snapshot(&normalized))
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.tuple() == package.tuple())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_release",
                    "the reviewed Slackware package is no longer in the release tree",
                )
            })?;
        if offer.arch != package.arch {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the Slackware offer architecture changed",
            ));
        }
        let signature = fs::read(paths.staging_root(&intake_key).join("input.asc"))
            .map_err(|_| PlanFailure::new("signature_missing", "the Slackware package signature is missing"))?;
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        slackware::verify_package_signature(&source.public_key, &signature, &bytes)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        snapshot_digest = Some(snapshot.digest);
    }
    let basename = package_name;
    let (_, _mounts) = prepare_slackware_mounts(paths, &intake_key, &basename)?;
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
    let target_id = slackware::target_id();
    let source_label = source
        .as_ref()
        .map(|source| source.base_url.clone())
        .unwrap_or_else(|| "Local Slackware package".to_owned());
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| slackware::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| slackware::METADATA_SIGNED_CHECKSUMS.to_owned());
    let snapshot_digest = snapshot_digest.unwrap_or_default();
    Ok(SlackInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: slackware::target_revision(),
        native_id: package.name.clone(),
        version: package.version.clone(),
        arch: package.arch.clone(),
        build: package.build.clone(),
        package_name: package.package_name.clone(),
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
        declared_dependencies: package.requires.clone(),
        scripts: package.scripts.clone(),
        interpreter: package.interpreter.clone(),
        files: package.files.clone(),
        resolved: vec![slackware::SlackTarget {
            name: package.name.clone(),
            version: package.version.clone(),
            arch: package.arch.clone(),
            build: package.build.clone(),
            filename: basename.clone(),
        }],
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
            "Check the pinned Slackware release tree, package identity and base prerequisites".to_owned(),
            "Keep install/doinst.sh inert until confirmation; installpkg runs only in the private guest".to_owned(),
            "Read the Slackware package log and owned entry back before publishing".to_owned(),
        ],
        warnings: vec![
            "Slackware pkgtools has no dependency solver; the single reviewed package is installed on the pinned base"
                .to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

pub async fn apply_slackware_install(paths: &DesktopPaths, plan: &SlackInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{guest, slackware};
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
    let _source = slackware_source(&Intent {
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
    if plan.source_key.is_some() {
        let expected = xbps_offer_snapshot(&Intent {
            offer_key: plan.offer_key.clone(),
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if expected.as_deref() != Some(plan.snapshot_digest.as_str()) {
            return Err(Failure::Known("stale_release".to_owned()));
        }
    }
    let basename = plan
        .resolved
        .first()
        .map(|target| target.filename.clone())
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let (_, mounts) = prepare_slackware_mounts(paths, &plan.intake_key, &basename)
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
        "scripts": plan.scripts,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            slackware::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            slackware::ownership_slot(&plan.native_id, &plan.arch),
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
    let installed = slackware::install_package(&slackware::SlackApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        basename: &basename,
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match slackware::observe_image(
        &image.id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if observed.package != plan.package_name {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_slackware_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn publish_slackware_install(
    paths: &DesktopPaths,
    plan: &SlackInstallPlan,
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
            package_identity: format!(
                "slackware:{}-{}-{}-{}",
                plan.native_id, plan.version, plan.arch, plan.build
            ),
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

pub async fn complete_slackware_install(paths: &DesktopPaths, plan: &SlackInstallPlan) -> Result<(), Failure> {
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
    let observed = crate::services::packages::slackware::observe_image(
        &image.id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if observed.package != plan.package_name {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_slackware_install(paths, plan, profile, &image.id).await
}

pub async fn observe_slackware_install(plan: &SlackInstallPlan) -> Observation {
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
    match crate::services::packages::slackware::observe_image(
        &image_id,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.build,
        &plan.files,
    )
    .await
    {
        Ok(observed) if observed.package == plan.package_name => Observation::Exact,
        _ => Observation::Different,
    }
}
