use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PacmanInstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    #[serde(default)]
    pub mode: String,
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
    pub resolved: Vec<crate::services::packages::pacman::PacmanTarget>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub snapshot: String,
    pub snapshot_digest: String,
    pub recipe: Option<RecipeProvenance>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct PacmanSourceConfig {
    pub(super) profile: String,
    pub(super) base_url: String,
    pub(super) repo_id: String,
    pub(super) architectures: Vec<String>,
    pub(super) release: String,
    pub(super) key_id: String,
    pub(super) public_key: String,
    pub(super) pacman_conf: String,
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
    pub(super) official: bool,
}

pub(super) fn pacman_config_from_normalized(
    normalized: crate::services::packages::pacman::NormalizedPacmanSource,
    source_key: String,
    source_revision: i64,
) -> PacmanSourceConfig {
    PacmanSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        release: normalized.release,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        pacman_conf: normalized.pacman_conf,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        trust: normalized.trust,
        metadata_trust: normalized.metadata_trust,
        source_key,
        source_revision,
        official: normalized.official,
    }
}

pub(super) async fn pacman_source(intent: &Intent) -> Result<Option<PacmanSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Arch source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Arch source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Arch source changed; refresh the catalog",
        ));
    }
    let definition = crate::services::sources::normalize(&crate::services::sources::definition_from_row(&source))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let normalized = crate::services::sources::pacman_definition(&definition);
    Ok(Some(PacmanSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        release: normalized.release,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        pacman_conf: normalized.pacman_conf,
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
        official: false,
    }))
}

pub(super) async fn pacman_plan_source(intent: &Intent) -> Result<Option<PacmanSourceConfig>, PlanFailure> {
    if let Some(source) = pacman_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::pacman_source()
    {
        return Ok(Some(pacman_config_from_normalized(normalized, String::new(), 0)));
    }
    Ok(None)
}

pub(super) fn prepare_pacman_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&PacmanSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::pacman;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.pkg.tar.zst");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let staged_signature = paths.staging_root(intake_key).join("input.sig");
    if staged_signature.exists() {
        let signature = root.join("payload.pkg.tar.zst.sig");
        link_or_copy(&staged_signature, &signature).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    }
    if let Some(source) = source {
        let normalized = pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: source.official,
        };
        pacman::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        pacman::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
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

pub async fn plan_pacman_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<PacmanInstallPlan, PlanFailure> {
    use crate::services::packages::{guest, pacman};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Arch package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package = blocking_plan(move || {
        pacman::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message))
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
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(manager) = crate::services::packages::host::detect()
        && matches!(manager, crate::services::packages::host::HostManager::Pacman)
        && manager.accepts_arch(&package.arch)
    {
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
        let payload_path = paths.staging_root(&intake_key).join("payload.pkg.tar.zst");
        link_or_copy(&staged, &payload_path).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let scratch = paths.staging_root(&intake_key).join("native");
        fs::create_dir_all(&scratch).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let native = crate::services::packages::host::resolve(
            &manager,
            &payload_path,
            &package.name,
            &package.full_version(),
            &package.arch,
            &scratch,
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let resolved: Vec<pacman::PacmanTarget> = native
            .resolved
            .iter()
            .filter_map(|item| {
                let (name, version) = item.split_once(' ')?;
                Some(pacman::PacmanTarget {
                    name: name.to_owned(),
                    version: version.to_owned(),
                    filename: format!("{name}-{version}"),
                    repo: "host".to_owned(),
                })
            })
            .collect();
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host pacman package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local Arch package".to_owned());
        return Ok(PacmanInstallPlan {
            installation_key,
            operation_key: operation_key.to_owned(),
            intake_key,
            mode: "native".to_owned(),
            provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
            profile: manager.profile(),
            target_id: target_id.clone(),
            target_revision: "host".to_owned(),
            native_id: package.name.clone(),
            version: package.full_version(),
            arch: package.arch.clone(),
            package_name: package.package_name(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.compressed_size,
            trust: "host_repository".to_owned(),
            metadata_trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            offer_generation: None,
            declared_dependencies: package.depends.clone(),
            resolved,
            installed_bytes: package.installed_size,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host pacman package · {}", package.name),
            snapshot: "host".to_owned(),
            snapshot_digest: String::new(),
            recipe: None,
            effects: vec![
                format!(
                    "Install {} {} with the host pacman package manager",
                    package.name,
                    package.full_version()
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed version with pacman before publishing".to_owned(),
            ],
            warnings,
        });
    }
    let profile = guest::arch_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Arch target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = pacman_plan_source(intent).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let (snapshot, offers) = if let Some(source) = source.as_ref()
        && !source.official
    {
        let normalized = pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: false,
        };
        let snapshot = pacman::fetch_snapshot(&normalized)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.name == package.name && offer.full_version() == package.full_version())
            .ok_or_else(|| {
                PlanFailure::new(
                    "stale_snapshot",
                    "the reviewed Arch package is no longer in the signed repository snapshot",
                )
            })?;
        if offer.arch != package.arch || offer.sha256 != package.sha256 {
            return Err(PlanFailure::new(
                "artifact_changed",
                "the reviewed Arch package no longer matches the signed snapshot",
            ));
        }
        let signature_path = paths.staging_root(&intake_key).join("input.sig");
        let signature = fs::read(&signature_path)
            .map_err(|_| PlanFailure::new("signature_missing", "the Arch package signature is missing"))?;
        let package_bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        pacman::verify_detached(
            &source.public_key,
            &signature,
            &package_bytes,
            &pacman::scratch_dir().join("plan"),
            (source.trust == pacman::TRUST_OFFICIAL)
                .then_some(guest::arch_profile().native_key_fingerprints.as_slice()),
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        (Some(snapshot), true)
    } else {
        (None, false)
    };
    let (_, mounts) = prepare_pacman_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = (!offers).then_some("/home/ubuntu/aio/payload.pkg.tar.zst");
    let normalized = source.as_ref().map(|source| pacman::NormalizedPacmanSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        release: source.release.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        pacman_conf: source.pacman_conf.clone(),
        key_path: source.key_path.clone(),
        trust: source.trust.clone(),
        metadata_trust: source.metadata_trust.clone(),
        official: source.official,
    });
    let snapshot_digest = snapshot.as_ref().map(|snapshot| snapshot.digest.clone());
    let plan = pacman::resolve_transaction(&pacman::PacmanResolveRequest {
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
        local_replaces: &package.replaces,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the pacman resolver requested a non-install action",
        ));
    }
    let snapshot_digest = snapshot_digest.unwrap_or_else(|| plan.snapshot_digest.clone());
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
    let source_label = if official {
        "Official Arch repositories".to_owned()
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local Arch package".to_owned())
    };
    let trust = source
        .as_ref()
        .map(|source| source.trust.clone())
        .unwrap_or_else(|| pacman::TRUST_LOCAL.to_owned());
    let metadata_trust = source
        .as_ref()
        .map(|source| source.metadata_trust.clone())
        .unwrap_or_else(|| pacman::METADATA_LOCAL.to_owned());
    let target_id = pacman::target_id();
    Ok(PacmanInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: pacman::target_revision(),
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
        source_key: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_key.clone())
        },
        source_revision: if official {
            None
        } else {
            source.as_ref().map(|source| source.source_revision)
        },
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
        recipe: None,
        effects: if official {
            vec![
                "Resolve missing dependencies from the official Arch repositories with the pinned Arch keyring"
                    .to_owned(),
                "Verify downloaded package signatures and apply the approved transaction".to_owned(),
                "Read the installed pacman database and file ownership back before publishing".to_owned(),
            ]
        } else {
            vec![
                "Verify the signed Arch sync database and exact package checksum".to_owned(),
                "Resolve and apply the exact pacman transaction against one coherent snapshot".to_owned(),
                "Read the installed pacman database and file ownership back before publishing".to_owned(),
            ]
        },
        warnings: vec![
            "Arch is rolling: a changed sync database requires a new review, never a partial upgrade.".to_owned(),
            "The shared base layers and user data are kept on removal.".to_owned(),
        ],
    })
}

pub async fn apply_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    if plan.mode == "native" {
        return apply_native_pacman_install(paths, plan).await;
    }
    use crate::services::packages::{guest, pacman};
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
    let source = pacman_source(&Intent {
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
    let official = plan.source_key.is_none() && plan.recipe.is_none() && plan.trust == pacman::TRUST_OFFICIAL;
    let normalized = if official {
        crate::services::packages::official::pacman_source()
    } else {
        source.as_ref().map(|source| pacman::NormalizedPacmanSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            release: source.release.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            pacman_conf: source.pacman_conf.clone(),
            key_path: source.key_path.clone(),
            trust: source.trust.clone(),
            metadata_trust: source.metadata_trust.clone(),
            official: false,
        })
    };
    if let Some(normalized) = normalized.as_ref()
        && !official
    {
        let snapshot = pacman::fetch_snapshot(normalized)
            .await
            .map_err(|error| Failure::Known(error.code.to_owned()))?;
        if snapshot.digest != plan.snapshot_digest {
            return Err(Failure::Known("stale_snapshot".to_owned()));
        }
    }
    let mount_source = if official {
        normalized
            .clone()
            .map(|normalized| pacman_config_from_normalized(normalized, String::new(), 0))
    } else {
        source
    };
    let (_, mounts) = prepare_pacman_mounts(paths, &plan.intake_key, mount_source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let origin_json = serde_json::json!({
        "kind": if plan.recipe.is_some() { "recipe" } else if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
        "snapshot": plan.snapshot,
        "snapshot_digest": plan.snapshot_digest,
        "recipe": plan.recipe,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0{}",
            pacman::ownership_slot(&plan.native_id, &plan.arch)
        )),
        app_key: sha256_hex(format!(
            "app\0{}\0{}",
            pacman::ownership_slot(&plan.native_id, &plan.arch),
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
    let installed = pacman::install_transaction(&pacman::PacmanApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: plan
            .source_key
            .is_none()
            .then_some("/home/ubuntu/aio/payload.pkg.tar.zst"),
        targets: &plan.resolved,
        expected_snapshot: plan.source_key.is_some().then_some(plan.snapshot_digest.as_str()),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match pacman::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed_version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if observed_version != plan.version || observed.arch != plan.arch {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_pacman_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn apply_native_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Pacman) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.pkg.tar.zst")?;
    apply_native_install(
        paths,
        &plan.installation_key,
        &plan.operation_key,
        &plan.profile,
        &manager,
        &plan.native_id,
        &plan.version,
        &plan.arch,
        &plan.channel,
        &plan.display_name,
        &plan.source_label,
        &plan.source_sha256,
        &plan.entry_id,
        &plan.executable,
        &payload,
    )
    .await
}

pub(super) async fn publish_pacman_install(
    paths: &DesktopPaths,
    plan: &PacmanInstallPlan,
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
            kind: if plan.recipe.is_some() {
                "recipe"
            } else if plan.source_key.is_some() {
                "source"
            } else {
                "file"
            }
            .to_owned(),
            label: plan.source_label.clone(),
            source_key: plan
                .recipe
                .as_ref()
                .and_then(|recipe| recipe.source_key.clone())
                .or_else(|| plan.source_key.clone()),
        },
        artifact_pin: plan.source_sha256.clone(),
        inventory_digest: None,
        locator: crate::services::library::Locator::Guest {
            image_id: image_id.to_owned(),
            profile_digest: guest::profile_digest_for(profile),
            package_identity: format!("pacman:{}-{}-{}", plan.native_id, plan.version, plan.arch),
            entry_id: sha256_hex(plan.entry_id.as_bytes())[..32].to_owned(),
            executable: plan.executable.clone(),
            recipe_digest: plan.recipe.as_ref().map(|recipe| recipe.graph_digest.clone()),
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

pub async fn complete_pacman_install(paths: &DesktopPaths, plan: &PacmanInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::guest;
    if plan.mode == "native" {
        return complete_native_install(
            paths,
            &plan.installation_key,
            &plan.operation_key,
            &plan.profile,
            &plan.native_id,
            &plan.version,
            &plan.arch,
            &plan.channel,
            &plan.source_label,
            &plan.source_sha256,
            &plan.entry_id,
            &plan.executable,
        )
        .await;
    }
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
    let observed = crate::services::packages::pacman::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if version != plan.version || observed.arch != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_pacman_install(paths, plan, profile, &image.id).await
}

pub async fn observe_pacman_install(plan: &PacmanInstallPlan) -> Observation {
    if plan.mode == "native" {
        return observe_native_install(&plan.installation_key, &plan.native_id, &plan.version, &plan.arch).await;
    }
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
    match crate::services::packages::pacman::observe_image(&image_id, &plan.native_id).await {
        Ok(observed) => {
            let version = match observed.epoch {
                Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                None => format!("{}-{}", observed.version, observed.release),
            };
            if version == plan.version && observed.arch == plan.arch {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Err(_) => Observation::Different,
    }
}
