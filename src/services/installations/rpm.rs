use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RpmInstallPlan {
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
    pub nevra: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub offer_generation: Option<String>,
    pub declared_dependencies: Vec<String>,
    pub resolved: Vec<String>,
    pub installed_bytes: u64,
    pub entry_id: String,
    pub executable: Vec<String>,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct RpmSourceConfig {
    pub(super) profile: String,
    pub(super) base_url: String,
    pub(super) release: String,
    pub(super) repo_id: String,
    pub(super) architectures: Vec<String>,
    pub(super) key_id: String,
    pub(super) public_key: String,
    pub(super) repo_file: String,
    pub(super) fingerprint: String,
    pub(super) endpoint_key: String,
    pub(super) cache_key: String,
    pub(super) config_json: String,
    pub(super) verification_json: String,
    pub(super) key_path: String,
    pub(super) source_key: String,
    pub(super) source_revision: i64,
    pub(super) official: bool,
}

pub(super) async fn rpm_source(intent: &Intent) -> Result<Option<RpmSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Fedora source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Fedora source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Fedora source changed; refresh the catalog",
        ));
    }
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    let base_url = config
        .get("base_url")
        .and_then(|value| value.as_str())
        .ok_or_else(|| PlanFailure::new("invalid_source", "the Fedora source URL is missing"))?
        .to_owned();
    let options = config.get("options").cloned().unwrap_or_default();
    let architectures = options
        .get("architectures")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let public_key = verification
        .get("public_key")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let key_id = verification
        .get("key_id")
        .and_then(|value| value.as_str())
        .unwrap_or("fedora")
        .to_owned();
    let release = options
        .get("release")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let repo_id = options
        .get("repo_id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned();
    let normalized = crate::services::packages::dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: source.label.clone(),
        enabled: source.enabled,
        base_url,
        release,
        repo_id,
        architectures,
        key_id,
        public_key,
        fingerprint: verification
            .get("fingerprint")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: crate::services::library::sha256_hex(source.endpoint_key.as_bytes()),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: String::new(),
        key_path: String::new(),
        trust: source.trust.clone(),
    };
    let mut normalized = normalized;
    normalized.repo_file = format!(
        "[{}]\nname=AIO {}\nbaseurl={}\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=0\nskip_if_unavailable=0\ngpgkey=file:///home/ubuntu/aio/keyrings/{}.asc\nmetadata_expire=0\n",
        normalized.repo_id, normalized.label, normalized.base_url, normalized.key_id
    );
    normalized.key_path = format!("/home/ubuntu/aio/keyrings/{}.asc", normalized.key_id);
    Ok(Some(RpmSourceConfig {
        profile: normalized.profile,
        base_url: normalized.base_url,
        release: normalized.release,
        repo_id: normalized.repo_id,
        architectures: normalized.architectures,
        key_id: normalized.key_id,
        public_key: normalized.public_key,
        repo_file: normalized.repo_file,
        fingerprint: normalized.fingerprint,
        endpoint_key: normalized.endpoint_key,
        cache_key: normalized.cache_key,
        config_json: normalized.config_json,
        verification_json: normalized.verification_json,
        key_path: normalized.key_path,
        source_key: source.public_key,
        source_revision: source.revision,
        official: false,
    }))
}

pub(super) async fn rpm_plan_source(intent: &Intent) -> Result<Option<RpmSourceConfig>, PlanFailure> {
    if let Some(source) = rpm_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::dnf_source()
    {
        return Ok(Some(RpmSourceConfig {
            profile: normalized.profile,
            base_url: normalized.base_url,
            release: normalized.release,
            repo_id: normalized.repo_id,
            architectures: normalized.architectures,
            key_id: normalized.key_id,
            public_key: normalized.public_key,
            repo_file: normalized.repo_file,
            fingerprint: normalized.fingerprint,
            endpoint_key: normalized.endpoint_key,
            cache_key: normalized.cache_key,
            config_json: normalized.config_json,
            verification_json: normalized.verification_json,
            key_path: normalized.key_path,
            source_key: String::new(),
            source_revision: 0,
            official: true,
        }));
    }
    Ok(None)
}

pub(super) fn prepare_rpm_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&RpmSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    use crate::services::packages::dnf;
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.rpm");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        let normalized = dnf::NormalizedDnfSource {
            profile: source.profile.clone(),
            label: String::new(),
            enabled: true,
            base_url: source.base_url.clone(),
            release: source.release.clone(),
            repo_id: source.repo_id.clone(),
            architectures: source.architectures.clone(),
            key_id: source.key_id.clone(),
            public_key: source.public_key.clone(),
            fingerprint: source.fingerprint.clone(),
            endpoint_key: source.endpoint_key.clone(),
            cache_key: source.cache_key.clone(),
            config_json: source.config_json.clone(),
            verification_json: source.verification_json.clone(),
            repo_file: source.repo_file.clone(),
            key_path: source.key_path.clone(),
            trust: crate::services::packages::dnf::TRUST_PACKAGE_SIGNED.to_owned(),
        };
        dnf::prepare_scratch(&root, &normalized).map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        dnf::prepare_offline_scratch(&root).map_err(|error| PlanFailure::new(error.code, error.message))?;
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

pub async fn plan_rpm_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<RpmInstallPlan, PlanFailure> {
    use crate::services::packages::{dnf, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged RPM package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let package =
        blocking_plan(move || dnf::inspect(&inspect_path).map_err(|error| PlanFailure::new(error.code, error.message)))
            .await?;
    if package.is_source() {
        return Err(PlanFailure::new(
            "source_rpm",
            "a source RPM cannot be installed as a binary package",
        ));
    }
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
        && matches!(manager, crate::services::packages::host::HostManager::Dnf5 { .. })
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
        let payload_path = paths.staging_root(&intake_key).join("payload.rpm");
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
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host DNF5 package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local RPM package".to_owned());
        return Ok(RpmInstallPlan {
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
            nevra: package.nevra(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.size,
            trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            offer_generation: None,
            declared_dependencies: package.requires.clone(),
            resolved: native.resolved,
            installed_bytes: native.installed_bytes,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host DNF5 package · {}", package.name),
            effects: vec![
                format!(
                    "Install {} {} with the host DNF5 package manager",
                    package.name,
                    package.full_version()
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed NEVRA with rpm before publishing".to_owned(),
            ],
            warnings,
        });
    }
    let profile = guest::fedora_profile();
    if !package.compatible_with(&profile.guest_arch) {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "this package architecture does not fit the Fedora target",
        ));
    }
    let runtime = guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let source = rpm_plan_source(intent).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let (_, mounts) = prepare_rpm_mounts(paths, &intake_key, source.as_ref())?;
    let local_path = if source.is_none() || official {
        Some("/home/ubuntu/aio/payload.rpm")
    } else {
        None
    };
    let nevra = package.nevra();
    let normalized = source.as_ref().map(|source| dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: source.repo_file.clone(),
        key_path: source.key_path.clone(),
        trust: dnf::TRUST_PACKAGE_SIGNED.to_owned(),
    });
    let plan = dnf::resolve_transaction(&dnf::RpmResolveRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key: &installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path,
        nevra: &nevra,
        verify_local: !official,
    })
    .await
    .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if !plan.other.is_empty() {
        return Err(PlanFailure::new(
            "unapproved_transaction",
            "the Fedora resolver requested a non-install action",
        ));
    }
    if !plan.install.iter().any(|item| item == &nevra)
        && !plan
            .install
            .iter()
            .any(|item| item.starts_with(&format!("{}-", package.name)))
    {
        return Err(PlanFailure::new(
            "resolve_mismatch",
            "the resolver did not select the reviewed package",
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
    let source_label = if official {
        "Official Fedora repositories".to_owned()
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local RPM package".to_owned())
    };
    let trust = if official {
        "official_repository"
    } else if source.is_some() {
        dnf::TRUST_PACKAGE_SIGNED
    } else {
        dnf::TRUST_LOCAL
    };
    let target_id = dnf::target_id();
    Ok(RpmInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: target_id.clone(),
        target_revision: dnf::target_revision(),
        native_id: package.name.clone(),
        version: package.full_version(),
        arch: package.arch.clone(),
        nevra,
        channel: target_id.clone(),
        display_name,
        source_label,
        source_sha256: package.sha256.clone(),
        source_size: package.size,
        trust: trust.to_owned(),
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
        declared_dependencies: package.requires.clone(),
        resolved: plan.install.clone(),
        installed_bytes: package.installed_size.unwrap_or(0) * 1024,
        entry_id,
        executable,
        runtime_reference: runtime.reference.clone(),
        runtime_digest: runtime.id,
        location_label: format!("guest image · {target_id}"),
        effects: vec![
            "Resolve the exact RPM and its dependencies with the stored DNF5 transaction".to_owned(),
            "Verify package signatures and apply the approved transaction".to_owned(),
            "Read the installed NEVRA and file ownership back with rpm before publishing".to_owned(),
        ],
        warnings: vec!["The shared base layers and user data are kept on removal.".to_owned()],
    })
}

pub async fn apply_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{dnf, guest};
    if plan.mode == "native" {
        return apply_native_rpm_install(paths, plan).await;
    }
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
    let source = rpm_plan_source(&Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        offer_key: plan.offer_key.clone(),
        ..Intent::default()
    })
    .await
    .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let official = source.as_ref().is_some_and(|source| source.official);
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
    let (_, mounts) = prepare_rpm_mounts(paths, &plan.intake_key, source.as_ref()).map_err(|error| {
        eprintln!("mount error {} {}", error.code, error.message);
        Failure::Known(error.code.to_owned())
    })?;
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "target": plan.target_id,
        "trust": plan.trust,
    })
    .to_string();
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: sha256_hex(format!(
            "ownership\0rpm\0{}\0{}\0{}",
            plan.native_id, plan.arch, plan.version
        )),
        app_key: sha256_hex(format!("app\0rpm\0{}\0{}\0{}", plan.native_id, plan.arch, plan.version)),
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
    let normalized = source.as_ref().map(|source| dnf::NormalizedDnfSource {
        profile: source.profile.clone(),
        label: String::new(),
        enabled: true,
        base_url: source.base_url.clone(),
        release: source.release.clone(),
        repo_id: source.repo_id.clone(),
        architectures: source.architectures.clone(),
        key_id: source.key_id.clone(),
        public_key: source.public_key.clone(),
        fingerprint: source.fingerprint.clone(),
        endpoint_key: source.endpoint_key.clone(),
        cache_key: source.cache_key.clone(),
        config_json: source.config_json.clone(),
        verification_json: source.verification_json.clone(),
        repo_file: source.repo_file.clone(),
        key_path: source.key_path.clone(),
        trust: dnf::TRUST_PACKAGE_SIGNED.to_owned(),
    });
    let nevras: Vec<String> = plan
        .resolved
        .iter()
        .filter(|nevra| *nevra != &plan.nevra)
        .cloned()
        .collect();
    let log_path = crate::services::operation_log::log_path(&paths.data_dir, &plan.operation_key);
    let installed = dnf::install_transaction(&dnf::RpmApplyRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        source: normalized.as_ref(),
        local_path: Some("/home/ubuntu/aio/payload.rpm"),
        nevras: &nevras,
        verify_local: !official,
        log_path: log_path.as_deref(),
    })
    .await;
    let image = match installed {
        Ok(image) => image,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: reading back the installed RPM identity…",
    );
    let observed = match dnf::observe_image(&image.id, &plan.native_id).await {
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
    crate::services::operation_log::append_line(
        &paths.data_dir,
        &plan.operation_key,
        "AIO PAC Manager: publishing the desktop entry and installation receipt…",
    );
    publish_rpm_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn apply_native_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Dnf5 { .. }) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.rpm")?;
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

pub(super) async fn publish_rpm_install(
    paths: &DesktopPaths,
    plan: &RpmInstallPlan,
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
            package_identity: format!("rpm:{}", plan.nevra),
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
        "UPDATE installations SET state = 'installed', revision = revision + 1, locator_json = {locator_json},
         receipt_json = {receipt_json}, receipt_digest = {digest}, installed_at = CURRENT_TIMESTAMP,
         last_observed_at = CURRENT_TIMESTAMP, problem_code = NULL, updated_at = CURRENT_TIMESTAMP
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

/// Finish a post-commit receipt after a restart. The derived image and labels
/// prove the exact effect even when the process died before writing the receipt.
pub async fn complete_rpm_install(paths: &DesktopPaths, plan: &RpmInstallPlan) -> Result<(), Failure> {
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
    let observed = crate::services::packages::dnf::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let version = match observed.epoch {
        Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
        None => format!("{}-{}", observed.version, observed.release),
    };
    if version != plan.version || observed.arch != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_rpm_install(paths, plan, profile, &image.id).await
}

pub async fn observe_rpm_install(plan: &RpmInstallPlan) -> Observation {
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
    match crate::services::packages::dnf::observe_image(&image_id, &plan.native_id).await {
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
