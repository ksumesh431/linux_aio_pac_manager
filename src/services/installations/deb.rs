use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebInstallPlan {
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
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    pub trust: String,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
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
pub(super) struct DebSourceConfig {
    pub(super) profile: String,
    pub(super) base_url: String,
    pub(super) suite: String,
    pub(super) components: Vec<String>,
    pub(super) architectures: Vec<String>,
    pub(super) key_id: String,
    pub(super) public_key: String,
    pub(super) source_key: String,
    pub(super) source_revision: i64,
    pub(super) official: bool,
}

pub(super) async fn deb_source(intent: &Intent) -> Result<Option<DebSourceConfig>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the Debian source no longer exists"))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the Debian source is disabled"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new(
            "stale",
            "the Debian source changed; refresh the catalog",
        ));
    }
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    let base_url = config
        .get("base_url")
        .and_then(|value| value.as_str())
        .ok_or_else(|| PlanFailure::new("invalid_source", "the Debian source URL is missing"))?
        .to_owned();
    let options = config.get("options").cloned().unwrap_or_default();
    let components = options
        .get("components")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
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
    Ok(Some(DebSourceConfig {
        profile: source.profile,
        base_url,
        suite: options
            .get("suite")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        components,
        architectures,
        key_id: verification
            .get("key_id")
            .and_then(|value| value.as_str())
            .unwrap_or("debian-archive")
            .to_owned(),
        public_key: verification
            .get("public_key")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        source_key: source.public_key,
        source_revision: source.revision,
        official: false,
    }))
}

pub(super) async fn deb_plan_source(
    intent: &Intent,
    profile: &crate::services::packages::guest::GuestProfile,
) -> Result<Option<DebSourceConfig>, PlanFailure> {
    if let Some(source) = deb_source(intent).await? {
        return Ok(Some(source));
    }
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(normalized) = crate::services::packages::official::apt_source(profile)
    {
        return Ok(Some(DebSourceConfig {
            profile: normalized.profile,
            base_url: normalized.base_url,
            suite: normalized.suite,
            components: normalized.components,
            architectures: normalized.architectures,
            key_id: normalized.key_id,
            public_key: normalized.public_key,
            source_key: String::new(),
            source_revision: 0,
            official: true,
        }));
    }
    Ok(None)
}

pub(super) fn prepare_deb_mounts(
    paths: &DesktopPaths,
    intake_key: &str,
    source: Option<&DebSourceConfig>,
) -> Result<(PathBuf, Vec<crate::services::packages::guest::InstallerMount>), PlanFailure> {
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    let root = paths.staging_root(intake_key).join("guest");
    fs::create_dir_all(&root).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let payload = root.join("payload.deb");
    link_or_copy(&staged, &payload).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    if let Some(source) = source {
        let suites = if source.official {
            crate::services::packages::official::apt_guest_suites(&source.profile, &source.suite)
        } else {
            source.suite.clone()
        };
        crate::services::packages::apt::prepare_guest_source(
            &root,
            &crate::services::packages::apt::GuestSource {
                key_id: &source.key_id,
                base_url: &source.base_url,
                suite: &suites,
                components: &source.components,
                architectures: &source.architectures,
                public_key: &source.public_key,
            },
        )
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    } else {
        crate::services::packages::apt::prepare_offline_scratch(&root)
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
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

pub(super) fn deb_entry(
    package: &str,
    payload: &crate::services::packages::apt::DebPayload,
) -> Option<(String, Vec<String>, String)> {
    if let (Some(entry), Some(command)) = (payload.desktop_entry.as_ref(), payload.entry_command.as_ref())
        && !command.is_empty()
    {
        let executable = if command[0].starts_with('/') {
            command[0].clone()
        } else {
            payload
                .files
                .iter()
                .find(|path| path.ends_with(&format!("/{}", command[0])))
                .map(|path| format!("/{path}"))
                .or_else(|| Some(format!("/usr/bin/{}", command[0])))
                .unwrap_or_else(|| command[0].clone())
        };
        let mut command = command.clone();
        command[0] = executable.clone();
        return Some((
            entry.clone(),
            command,
            payload.display_name.clone().unwrap_or_else(|| package.to_owned()),
        ));
    }
    let executable = payload
        .files
        .iter()
        .find(|path| path == &&format!("usr/bin/{package}") || path.ends_with(&format!("/{package}")))
        .map(|path| format!("/{path}"))?;
    Some((executable.clone(), vec![executable], package.to_owned()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebTargetChoice {
    pub id: String,
    pub revision: String,
    pub family: String,
    pub release: String,
    pub suite: String,
    pub profile: String,
    pub profile_digest: String,
    pub guest_arch: String,
    pub runtime_reference: String,
    pub runtime_digest: String,
    pub resolved: Vec<String>,
    pub viable: bool,
    pub reason: Option<String>,
}

pub enum DebPlanOutcome {
    Ready(Box<DebInstallPlan>),
    Choice {
        marker: String,
        targets: Vec<DebTargetChoice>,
    },
}

pub(super) async fn deb_candidates(
    paths: &DesktopPaths,
    intent: &Intent,
    operation_key: &str,
    package: &crate::services::packages::apt::DebPackage,
) -> Result<Vec<DebTargetChoice>, PlanFailure> {
    use crate::services::packages::{apt, guest};
    let source = deb_source(intent).await?;
    let profiles: Vec<&'static guest::GuestProfile> = match source.as_ref() {
        Some(source) => vec![
            apt::profile_for(&source.profile)
                .ok_or_else(|| PlanFailure::new("unsupported_source", "the source profile is not pinned"))?,
        ],
        None if intent.source_key.is_none() && intent.offer_key.is_none() => vec![
            apt::profile_for("ubuntu")
                .ok_or_else(|| PlanFailure::new("unsupported_source", "the Ubuntu profile is not pinned"))?,
        ],
        None => apt::profiles().to_vec(),
    };
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Debian package is missing"))?;
    let mut candidates = Vec::new();
    for profile in profiles {
        let plan_source = deb_plan_source(intent, profile).await?;
        let (_, mounts) = prepare_deb_mounts(paths, intake_key, plan_source.as_ref())?;
        let suite = source
            .as_ref()
            .map(|source| source.suite.clone())
            .or_else(|| profile.apt_suite.clone())
            .unwrap_or_default();
        let components = source
            .as_ref()
            .map(|source| source.components.clone())
            .unwrap_or_else(|| vec!["main".to_owned()]);
        let architectures = source
            .as_ref()
            .map(|source| source.architectures.clone())
            .unwrap_or_else(|| vec![profile.guest_arch.clone()]);
        let target = apt::target_from_parts(profile, &suite, &components, &architectures);
        let mut candidate = DebTargetChoice {
            id: target.id.clone(),
            revision: target.revision(),
            family: target.family.clone(),
            release: target.release.clone(),
            suite: target.suite.clone(),
            profile: target.profile.clone(),
            profile_digest: target.profile_digest.clone(),
            guest_arch: target.guest_arch.clone(),
            runtime_reference: target.test_image_reference.clone(),
            runtime_digest: target.test_image_digest.clone(),
            resolved: Vec::new(),
            viable: false,
            reason: None,
        };
        if package.architecture != "all" && package.architecture != profile.guest_arch {
            candidate.reason = Some("incompatible_arch".to_owned());
            candidates.push(candidate);
            continue;
        }
        let runtime = match guest::ensure_runtime_image(profile).await {
            Ok(runtime) => runtime,
            Err(error) => {
                candidate.reason = Some(error.code.to_owned());
                candidates.push(candidate);
                continue;
            }
        };
        candidate.runtime_reference = runtime.reference.clone();
        candidate.runtime_digest = runtime.id.clone();
        let simulated = apt::simulate_staged(&apt::AptSimulationRequest {
            profile,
            image_id: &runtime.id,
            operation_key,
            installation_key: intent.installation_key.as_deref().unwrap_or("target-probe"),
            mounts: &mounts,
            artifact_path: "/home/ubuntu/aio/payload.deb",
            update_sources: plan_source.is_some(),
            host_network: plan_source.is_some(),
        })
        .await;
        match simulated {
            Ok(plan) if !plan.remove.is_empty() => {
                candidate.reason = Some("unapproved_transaction".to_owned());
            }
            Ok(plan) if !plan.install.iter().any(|item| item == &package.package) => {
                candidate.reason = Some("resolve_mismatch".to_owned());
            }
            Ok(plan) => {
                candidate.resolved = plan.install;
                candidate.viable = true;
            }
            Err(error) => candidate.reason = Some(error.code.to_owned()),
        }
        candidates.push(candidate);
    }
    Ok(candidates)
}

pub async fn plan_deb_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<DebPlanOutcome, PlanFailure> {
    use crate::services::packages::{apt, guest};
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let intake_key = intent
        .intake_key
        .clone()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged Debian package is missing"))?;
    require_key(&intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged package key is invalid"))?;
    let staged = paths.staging_root(&intake_key).join("input");
    verify_staged_file(&staged)?;
    let inspect_path = staged.clone();
    let known_sha = intent.source_sha256.clone();
    let package = blocking_plan(move || {
        apt::inspect_with_sha256(&inspect_path, known_sha.as_deref())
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
    if intent.source_key.is_none()
        && intent.offer_key.is_none()
        && let Some(manager) = crate::services::packages::host::detect()
        && matches!(manager, crate::services::packages::host::HostManager::Apt { .. })
        && manager.accepts_arch(&package.architecture)
    {
        let payload_path = paths.staging_root(&intake_key).join("payload.deb");
        link_or_copy(&staged, &payload_path).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let entry_id = String::new();
        let executable: Vec<String> = Vec::new();
        let display_name = package.package.clone();
        let scratch = paths.staging_root(&intake_key).join("native");
        fs::create_dir_all(&scratch).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
        let native = crate::services::packages::host::resolve(
            &manager,
            &payload_path,
            &package.package,
            &package.version,
            &package.architecture,
            &scratch,
        )
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let mut warnings = native.warnings.clone();
        warnings.push(
            "This installs into the host system with the host APT package manager; administrator authorization is required."
                .to_owned(),
        );
        warnings
            .push("Removing it later removes only this package; dependencies installed for it may remain.".to_owned());
        let target_id = manager.target_id();
        let source_label = intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Local Debian package".to_owned());
        return Ok(DebPlanOutcome::Ready(Box::new(DebInstallPlan {
            installation_key,
            operation_key: operation_key.to_owned(),
            intake_key,
            mode: "native".to_owned(),
            provider: crate::services::packages::host::PROVIDER_NATIVE.to_owned(),
            profile: manager.profile(),
            target_id: target_id.clone(),
            target_revision: "host".to_owned(),
            native_id: package.package.clone(),
            version: package.version.clone(),
            arch: package.architecture.clone(),
            channel: target_id.clone(),
            display_name,
            source_label,
            source_sha256: package.sha256.clone(),
            source_size: package.size,
            trust: "host_repository".to_owned(),
            source_key: None,
            source_revision: None,
            offer_key: None,
            declared_dependencies: package
                .pre_depends
                .iter()
                .chain(package.depends.iter())
                .cloned()
                .collect(),
            resolved: native.resolved,
            installed_bytes: native.installed_bytes,
            entry_id,
            executable,
            runtime_reference: manager.runtime_reference(),
            runtime_digest: "host".to_owned(),
            location_label: format!("Host APT package · {}", package.package),
            effects: vec![
                format!(
                    "Install {} {} with the host APT package manager",
                    package.package, package.version
                ),
                "Resolve dependencies from the host's configured repositories".to_owned(),
                "Verify the installed version with dpkg-query before publishing".to_owned(),
            ],
            warnings,
        })));
    }
    let inspect_path = staged.clone();
    let package_name = package.package.clone();
    let payload = blocking_plan(move || {
        apt::inspect_payload_for(&inspect_path, &package_name)
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    let (entry_id, executable, display_name) = deb_entry(&package.package, &payload)
        .ok_or_else(|| PlanFailure::new("no_entrypoint", "the package has no desktop entry or executable entry"))?;
    let candidates = deb_candidates(paths, intent, operation_key, &package).await?;
    let viable: Vec<DebTargetChoice> = candidates.iter().filter(|item| item.viable).cloned().collect();
    if viable.is_empty() {
        let reasons: Vec<String> = candidates
            .iter()
            .map(|item| {
                format!(
                    "{}: {}",
                    item.id,
                    item.reason.as_deref().unwrap_or("no compatible target")
                )
            })
            .collect();
        let code = if candidates
            .iter()
            .all(|item| item.reason.as_deref() == Some("incompatible_arch"))
        {
            "incompatible_arch"
        } else {
            "no_compatible_target"
        };
        return Err(PlanFailure::new(
            code,
            format!("no APT target can install this package ({})", reasons.join("; ")),
        ));
    }
    let selected = match intent.target.as_deref() {
        Some(selected) => {
            let chosen = viable
                .iter()
                .find(|item| item.revision == selected)
                .or_else(|| candidates.iter().find(|item| item.revision == selected))
                .ok_or_else(|| {
                    PlanFailure::new(
                        "wrong_target",
                        "the chosen target does not match a pinned Debian or Ubuntu profile",
                    )
                })?;
            if !chosen.viable {
                return Err(PlanFailure::new(
                    "wrong_target",
                    format!(
                        "the chosen target is not viable: {}",
                        chosen.reason.as_deref().unwrap_or("unknown reason")
                    ),
                ));
            }
            chosen.clone()
        }
        None if viable.len() > 1 => {
            return Ok(DebPlanOutcome::Choice {
                marker: display_name,
                targets: viable,
            });
        }
        None => viable[0].clone(),
    };
    let profile = guest::profile_by_id(&selected.profile)
        .ok_or_else(|| PlanFailure::new("profile_changed", "the chosen guest profile is no longer pinned"))?;
    let source = deb_plan_source(intent, profile).await?;
    let official = source.as_ref().is_some_and(|source| source.official);
    let source_label = if official {
        format!("Official {} repositories", profile.family)
    } else {
        intent
            .source_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| source.as_ref().map(|source| source.base_url.clone()))
            .unwrap_or_else(|| "Local Debian package".to_owned())
    };
    let trust = if official {
        "official_repository"
    } else if source.is_some() {
        apt::TRUST_SIGNED_SUITE
    } else {
        apt::TRUST_LOCAL
    };
    let mut warnings = vec!["The shared base layers and user data are kept on removal.".to_owned()];
    if candidates.len() > 1 {
        let others: Vec<String> = candidates
            .iter()
            .filter(|item| item.revision != selected.revision)
            .map(|item| item.id.clone())
            .collect();
        warnings.push(if intent.target.is_some() {
            format!(
                "The {} target was selected in review; {} was not used.",
                selected.id,
                others.join(", ")
            )
        } else {
            format!(
                "Only the {} target is compatible with this package; {} is not viable.",
                selected.id,
                others.join(", ")
            )
        });
    }
    Ok(DebPlanOutcome::Ready(Box::new(DebInstallPlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        intake_key,
        mode: "guest".to_owned(),
        provider: guest::PROVIDER.to_owned(),
        profile: profile.id.clone(),
        target_id: selected.id.clone(),
        target_revision: selected.revision.clone(),
        native_id: package.package.clone(),
        version: package.version.clone(),
        arch: package.architecture.clone(),
        channel: selected.id.clone(),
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
        declared_dependencies: package
            .pre_depends
            .iter()
            .chain(package.depends.iter())
            .cloned()
            .collect(),
        resolved: selected.resolved.clone(),
        installed_bytes: package.installed_size.unwrap_or(0) * 1024,
        entry_id,
        executable,
        runtime_reference: selected.runtime_reference.clone(),
        runtime_digest: selected.runtime_digest.clone(),
        location_label: format!("guest image · {}", selected.id),
        effects: vec![
            "Resolve the exact package and its declared dependencies in a disposable guest".to_owned(),
            "Apply the approved transaction and publish one derived image".to_owned(),
            "Read the installed identity back with dpkg-query before publishing".to_owned(),
        ],
        warnings,
    })))
}

pub async fn apply_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::{apt, guest};
    if plan.mode == "native" {
        return apply_native_deb_install(paths, plan).await;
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
    let source = if plan.trust == "official_repository" {
        deb_plan_source(
            &Intent {
                source_key: None,
                offer_key: None,
                ..Intent::default()
            },
            profile,
        )
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
    } else {
        deb_source(&Intent {
            source_key: plan.source_key.clone(),
            source_revision: plan.source_revision,
            ..Intent::default()
        })
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?
    };
    let (_, mounts) = prepare_deb_mounts(paths, &plan.intake_key, source.as_ref())
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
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
            "ownership\0deb\0{}\0{}\0{}",
            plan.native_id, plan.arch, plan.version
        )),
        app_key: sha256_hex(format!("app\0deb\0{}\0{}\0{}", plan.native_id, plan.arch, plan.version)),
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
    let installed = apt::install_staged(&apt::AptStagedRequest {
        profile,
        image_id: &plan.runtime_digest,
        operation_key: &plan.operation_key,
        installation_key: &plan.installation_key,
        mounts: &mounts,
        package: &plan.native_id,
        version: &plan.version,
        architecture: &plan.arch,
        artifact_path: "/home/ubuntu/aio/payload.deb",
        approved: &plan.resolved,
        update_sources: source.is_some(),
        host_network: source.is_some(),
    })
    .await;
    let (_, image) = match installed {
        Ok(installed) => installed,
        Err(error) => {
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let observed = match apt::observe_image(&image.id, &plan.native_id).await {
        Ok(observed) => observed,
        Err(error) => {
            let _ = guest::remove_image(&image.id, &plan.installation_key).await;
            close_reservation(&plan.installation_key).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if observed.version != plan.version || observed.architecture != plan.arch {
        let _ = guest::remove_image(&image.id, &plan.installation_key).await;
        close_reservation(&plan.installation_key).await;
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_deb_install(paths, plan, profile, &image.id).await?;
    Ok(())
}

pub(super) async fn apply_native_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
    use crate::services::packages::host;
    let manager = host::detect().ok_or_else(|| Failure::Known("host_manager_changed".to_owned()))?;
    if !matches!(manager, host::HostManager::Apt { .. }) || plan.profile != manager.profile() {
        return Err(Failure::Known("host_manager_changed".to_owned()));
    }
    let payload = prepare_native_payload(paths, &plan.intake_key, "payload.deb")?;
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

pub(super) async fn publish_deb_install(
    paths: &DesktopPaths,
    plan: &DebInstallPlan,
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
            package_identity: format!("deb:{}={}:{}", plan.native_id, plan.version, plan.arch),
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
    .map_err(|error| Failure::Unknown(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Unknown("publication_failed".to_owned()));
    }
    Ok(())
}

pub async fn complete_deb_install(paths: &DesktopPaths, plan: &DebInstallPlan) -> Result<(), Failure> {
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
    let observed = crate::services::packages::apt::observe_image(&image.id, &plan.native_id)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if observed.version != plan.version || observed.architecture != plan.arch {
        return Err(Failure::Known("identity_changed".to_owned()));
    }
    publish_deb_install(paths, plan, profile, &image.id).await
}

pub(super) async fn observe_deb_install(plan: &DebInstallPlan) -> Observation {
    if plan.mode == "native" {
        return observe_native_install(&plan.installation_key, &plan.native_id, &plan.version, &plan.arch).await;
    }
    let Ok(Some(installation)) = load_installation(&plan.installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    let Some(receipt) = parse_stored_receipt(&installation) else {
        let Some(profile) = crate::services::packages::guest::profile_by_id(&plan.profile) else {
            return Observation::Different;
        };
        let Ok(tag) = crate::services::packages::guest::image_tag(&plan.installation_key, 1) else {
            return Observation::Different;
        };
        let labels = crate::services::packages::guest::labels_for(
            profile,
            &plan.operation_key,
            &plan.installation_key,
            "installed",
        );
        let Ok(image) = crate::services::packages::guest::verify_image_labels(&tag, &labels).await else {
            return Observation::Absent;
        };
        return match crate::services::packages::apt::observe_image(&image.id, &plan.native_id).await {
            Ok(observed)
                if observed.version == plan.version
                    && observed.architecture == plan.arch
                    && plan.executable.first().is_some_and(|path| {
                        observed
                            .files
                            .iter()
                            .map(String::as_str)
                            .any(|file| file == path.as_str())
                    }) =>
            {
                Observation::Exact
            }
            _ => Observation::Different,
        };
    };
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        executable,
        ..
    } = &receipt.locator
    else {
        return Observation::Different;
    };
    let Some(profile) = crate::services::packages::guest::profile_by_digest(profile_digest) else {
        return Observation::Different;
    };
    let labels = crate::services::packages::guest::labels_for(
        profile,
        &receipt.operation_key,
        &installation.public_key,
        "installed",
    );
    match crate::services::packages::guest::verify_image(image_id, image_id, &labels).await {
        Ok(_) => {}
        Err(_) => {
            return Observation::Absent;
        }
    }
    match crate::services::packages::apt::observe_image(image_id, &plan.native_id).await {
        Ok(observed) if observed.version == plan.version && observed.architecture == plan.arch => {
            let executable_present = executable.first().is_some_and(|path| {
                observed
                    .files
                    .iter()
                    .map(String::as_str)
                    .any(|file| file == path.as_str())
            });
            if executable_present {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Ok(_) => Observation::Different,
        Err(_) => Observation::Absent,
    }
}
