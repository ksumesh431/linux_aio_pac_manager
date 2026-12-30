use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    #[serde(default)]
    pub offer_key: Option<String>,
    #[serde(default)]
    pub offer_native_id: Option<String>,
    #[serde(default)]
    pub offer_channel: Option<String>,
    pub image_kind: String,
    pub metadata_source: String,
    pub has_icon: bool,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TarPlan {
    pub installation_key: String,
    pub operation_key: String,
    pub intake_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub source_label: String,
    pub source_sha256: String,
    pub source_size: u64,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    #[serde(default)]
    pub offer_key: Option<String>,
    #[serde(default)]
    pub offer_native_id: Option<String>,
    #[serde(default)]
    pub offer_channel: Option<String>,
    pub compression: String,
    pub wrapper: Option<String>,
    pub entry: Option<String>,
    pub working_dir: Option<String>,
    pub choices: Vec<String>,
    pub entry_count: u64,
    pub expanded_bytes: u64,
    pub inventory_digest: String,
    pub has_icon: bool,
    pub location_label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

/// Inspect the staged bytes and build the exact install review.
pub async fn plan_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<InstallPlan, PlanFailure> {
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged file reference is missing"))?;
    require_key(intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged file reference is invalid"))?;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;

    let source_sha256 = crate::services::library::sha256_file(&staged)
        .map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
    if let Some(expected) = &intent.source_sha256
        && expected != &source_sha256
    {
        return Err(PlanFailure::new(
            "input_changed",
            "the staged file changed since it was inspected",
        ));
    }
    let info = appimage::inspect(&staged).map_err(image_failure)?;
    if !appimage::filesystem_allows_exec(&paths.apps) {
        return Err(PlanFailure::new(
            "noexec_filesystem",
            "the application directory does not allow executables",
        ));
    }

    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "AppImage".to_owned());
    let display_name = info
        .metadata
        .name
        .clone()
        .unwrap_or_else(|| fallback_name(&source_label));
    let native_id = info
        .metadata
        .native_id
        .clone()
        .unwrap_or_else(|| format!("local.{}", &source_sha256[..16]));
    let ownership_key = ownership_key(&native_id, &info.arch);

    if let Some(existing) = Installation::query()
        .filter(Installation::ownership_key.eq(&ownership_key))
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

    let mut warnings = vec![
        "An installed AppImage is a native user program, not a sandbox. It runs with your user account.".to_owned(),
    ];
    if !appimage::fuse_available(Path::new(appimage::FUSE_DEVICE)) {
        warnings.push("FUSE is not available on this machine, so the image cannot start yet.".to_owned());
    }

    Ok(InstallPlan {
        installation_key: installation_key.clone(),
        operation_key: operation_key.to_owned(),
        intake_key: intake_key.to_owned(),
        provider: PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id,
        version: info.metadata.version.clone().unwrap_or_else(|| "unknown".to_owned()),
        arch: info.arch.clone(),
        channel: "local".to_owned(),
        display_name,
        source_label,
        source_sha256,
        source_size: info.size,
        source_key: intent.source_key.clone(),
        source_revision: intent.source_revision,
        offer_key: intent.offer_key.clone(),
        offer_native_id: intent.offer_native_id.clone(),
        offer_channel: intent.offer_channel.clone(),
        image_kind: info.kind.as_str().to_owned(),
        metadata_source: info.metadata_source.to_owned(),
        has_icon: info.icon.is_some(),
        location_label: format!("apps/{installation_key}/"),
        effects: vec![
            format!("Copy the AppImage to apps/{installation_key}/payload/app.AppImage"),
            "Add a private launcher and a desktop menu entry".to_owned(),
            "Keep your original file unchanged".to_owned(),
        ],
        warnings,
    })
}

/// Inspect a staged tar archive and build its install or entry-choice plan.
pub async fn plan_tar_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
    selected: Option<&str>,
) -> Result<TarPlan, PlanFailure> {
    let intake_key = intent
        .intake_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the staged file reference is missing"))?;
    require_key(intake_key).map_err(|_| PlanFailure::new("invalid_request", "the staged file reference is invalid"))?;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let staged = paths.staging_root(intake_key).join("input");
    verify_staged_file(&staged)?;
    if let Some(failure) = tar_family_refusal(&staged, intent.source_name.as_deref().unwrap_or("archive")) {
        return Err(failure);
    }
    let source_sha256 = crate::services::library::sha256_file(&staged)
        .map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
    if let Some(expected) = &intent.source_sha256
        && expected != &source_sha256
    {
        return Err(PlanFailure::new(
            "input_changed",
            "the staged archive changed since it was inspected",
        ));
    }
    let inspect_path = staged.clone();
    let preview = blocking_plan(move || {
        crate::services::packages::archive::inspect(&inspect_path)
            .map_err(|error| PlanFailure::new(error.code, error.message))
    })
    .await?;
    if preview.entry.is_none() && preview.choices.is_empty() {
        return Err(PlanFailure::new(
            "no_entrypoint",
            "the archive has no compatible executable entry",
        ));
    }
    let entry = match selected {
        Some(selected) => {
            if !preview.choices.iter().any(|choice| choice == selected) && preview.entry.as_deref() != Some(selected) {
                return Err(PlanFailure::new(
                    "invalid_choice",
                    "the selected entry is not in this plan",
                ));
            }
            Some(selected.to_owned())
        }
        None => preview.entry.clone(),
    };
    if !crate::services::packages::appimage::filesystem_allows_exec(&paths.apps) {
        return Err(PlanFailure::new(
            "noexec_filesystem",
            "the application directory does not allow executables",
        ));
    }

    let source_label = intent
        .source_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "archive".to_owned());
    let display_name = preview
        .metadata
        .name
        .clone()
        .unwrap_or_else(|| fallback_name(&source_label));
    let native_id = preview
        .metadata
        .native_id
        .clone()
        .unwrap_or_else(|| format!("local.{}", &source_sha256[..16]));
    let arch = host_arch().to_owned();
    let ownership_key = ownership_key(&native_id, &arch);
    if let Some(existing) = Installation::query()
        .filter(Installation::ownership_key.eq(&ownership_key))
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

    let work = paths.staging_root(intake_key).join("work");
    fs::create_dir_all(&work).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    set_mode(&work, 0o700).map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    let inventory_bytes = preview
        .inventory
        .to_json()
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    write_plan_file(&work.join("inventory.json"), &inventory_bytes)?;
    if let Some(icon) = &preview.metadata.icon {
        write_plan_file(&work.join("icon.png"), icon)?;
    }
    let inventory_digest = preview.inventory.digest();
    let working_dir = entry.as_ref().map(|entry| {
        let parent = entry.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        if parent.is_empty() {
            "payload".to_owned()
        } else {
            format!("payload/{parent}")
        }
    });
    let mut warnings =
        vec!["Extracted application files run natively with your user account, not in a sandbox.".to_owned()];
    if preview.wrapper.is_some() {
        warnings.push("One common top-level directory is treated as the application root.".to_owned());
    }
    let effects = vec![
        format!("Extract the archive into apps/{installation_key}/payload/"),
        if entry.is_some() {
            "Use the selected executable as the launch entry".to_owned()
        } else {
            "Choose one executable before installing".to_owned()
        },
        "Add a private launcher and a desktop menu entry".to_owned(),
        "Keep your original archive unchanged".to_owned(),
    ];

    Ok(TarPlan {
        installation_key: installation_key.clone(),
        operation_key: operation_key.to_owned(),
        intake_key: intake_key.to_owned(),
        provider: TAR_PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id,
        version: preview.metadata.version.clone().unwrap_or_else(|| "unknown".to_owned()),
        arch,
        channel: "local".to_owned(),
        display_name,
        source_label,
        source_sha256,
        source_size: fs::metadata(&staged).map(|metadata| metadata.len()).unwrap_or(0),
        source_key: intent.source_key.clone(),
        source_revision: intent.source_revision,
        offer_key: intent.offer_key.clone(),
        offer_native_id: intent.offer_native_id.clone(),
        offer_channel: intent.offer_channel.clone(),
        compression: preview.compression.as_str().to_owned(),
        wrapper: preview.wrapper.clone(),
        entry,
        working_dir,
        choices: preview.choices.clone(),
        entry_count: preview.inventory.paths.len() as u64,
        expanded_bytes: preview.total_bytes,
        inventory_digest,
        has_icon: preview.metadata.icon.is_some(),
        location_label: format!("apps/{installation_key}/"),
        effects,
        warnings,
    })
}

pub(super) fn write_plan_file(path: &Path, bytes: &[u8]) -> Result<(), PlanFailure> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let mut file = options
        .open(path)
        .map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    file.write_all(bytes)
        .map_err(|error| PlanFailure::new("storage", error.to_string()))?;
    file.sync_all()
        .map_err(|error| PlanFailure::new("storage", error.to_string()))
}

pub(super) async fn apply_install(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &InstallPlan,
) -> Result<(), Failure> {
    if plan.provider != PROVIDER || plan.profile != PROFILE || plan.arch != host_arch() {
        return Err(Failure::Known("unsupported_platform".to_owned()));
    }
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
    let existing = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if existing.is_some() {
        return Err(Failure::Known("already_installed".to_owned()));
    }
    let ownership = ownership_key(&plan.native_id, &plan.arch);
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

    // I1: reserve the slot before any other effect.
    let origin_json = serde_json::json!({
        "kind": if plan.source_key.is_some() { "source" } else { "file" },
        "label": plan.source_label,
        "sourceKey": plan.source_key,
    })
    .to_string();
    let update_binding_json = crate::services::updates::portable_binding_json(
        PROVIDER,
        PROFILE,
        plan.source_key.as_deref(),
        plan.source_revision,
        plan.offer_key.as_deref(),
        plan.offer_native_id.as_deref(),
        &plan.native_id,
        &plan.arch,
        plan.offer_channel.as_deref().unwrap_or(&plan.channel),
        &plan.source_sha256,
    )
    .await;
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: ownership.clone(),
        app_key: app_key(&plan.native_id, &plan.arch),
        provider: PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.channel.clone(),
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
        update_binding_json,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;

    let result = stage_and_publish(paths, applications, plan).await;
    if let Err(failure) = &result {
        if paths.app_dir(&plan.installation_key).exists() {
            return match failure {
                Failure::Known(message) => Err(Failure::Unknown(message.clone())),
                Failure::Unknown(message) => Err(Failure::Unknown(message.clone())),
            };
        }
        discard_portable_entry(paths, &plan.operation_key);
        close_reservation(&plan.installation_key).await;
    }
    result
}

pub(super) async fn apply_tar_install(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &TarPlan,
) -> Result<(), Failure> {
    if plan.provider != TAR_PROVIDER || plan.profile != PROFILE || plan.arch != host_arch() {
        return Err(Failure::Known("unsupported_platform".to_owned()));
    }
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
    let ownership = ownership_key(&plan.native_id, &plan.arch);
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
        "label": plan.source_label,
        "sourceKey": plan.source_key,
    })
    .to_string();
    let update_binding_json = crate::services::updates::portable_binding_json(
        TAR_PROVIDER,
        PROFILE,
        plan.source_key.as_deref(),
        plan.source_revision,
        plan.offer_key.as_deref(),
        plan.offer_native_id.as_deref(),
        &plan.native_id,
        &plan.arch,
        plan.offer_channel.as_deref().unwrap_or(&plan.channel),
        &plan.source_sha256,
    )
    .await;
    create!(Installation {
        public_key: plan.installation_key.clone(),
        ownership_key: ownership,
        app_key: app_key(&plan.native_id, &plan.arch),
        provider: TAR_PROVIDER.to_owned(),
        profile: PROFILE.to_owned(),
        native_id: plan.native_id.clone(),
        version: plan.version.clone(),
        arch: plan.arch.clone(),
        channel: plan.channel.clone(),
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
        update_binding_json,
    })
    .await
    .map_err(|error| {
        if laravel::db::is_unique_violation(&error) {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("database:{error}"))
        }
    })?;

    let result = stage_and_publish_tar(paths, applications, plan).await;
    if let Err(failure) = &result {
        if paths.app_dir(&plan.installation_key).exists() {
            return match failure {
                Failure::Known(message) => Err(Failure::Unknown(message.clone())),
                Failure::Unknown(message) => Err(Failure::Unknown(message.clone())),
            };
        }
        discard_portable_entry(paths, &plan.operation_key);
        close_reservation(&plan.installation_key).await;
    }
    result
}

pub(super) async fn stage_and_publish_tar(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &TarPlan,
) -> Result<(), Failure> {
    let staged = paths.staging_root(&plan.intake_key).join("input");
    if let Some(failure) = tar_family_refusal(&staged, &plan.source_label) {
        return Err(Failure::Known(failure.code.to_owned()));
    }
    let digest = crate::services::library::sha256_file(&staged)
        .map_err(|error| Failure::Known(format!("missing_input:{error}")))?;
    if digest != plan.source_sha256 {
        return Err(Failure::Known("input_changed".to_owned()));
    }
    let entry = plan
        .entry
        .as_deref()
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let work = paths.staging_root(&plan.intake_key).join("work");
    let inventory_bytes =
        fs::read(work.join("inventory.json")).map_err(|_| Failure::Known("input_expired".to_owned()))?;
    let inventory = crate::services::packages::archive::Inventory::parse(&inventory_bytes)
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if inventory.digest() != plan.inventory_digest || !inventory.paths.iter().any(|item| item.path == entry) {
        return Err(Failure::Known("input_changed".to_owned()));
    }
    let icon = if plan.has_icon {
        fs::read(work.join("icon.png")).ok()
    } else {
        None
    };
    let entry_path = format!("payload/{entry}");
    let spec = PublishSpec {
        installation_key: &plan.installation_key,
        operation_key: &plan.operation_key,
        provider: TAR_PROVIDER,
        profile: PROFILE,
        native_id: &plan.native_id,
        version: &plan.version,
        arch: &plan.arch,
        channel: &plan.channel,
        display_name: &plan.display_name,
        source_label: &plan.source_label,
        source_key: plan.source_key.as_deref(),
        artifact_pin: &plan.source_sha256,
        entry: &entry_path,
        working_dir: plan.working_dir.as_deref(),
        inventory_bytes: &inventory_bytes,
        icon: icon.as_deref(),
    };
    publish_portable(paths, applications, spec, |payload| {
        crate::services::packages::archive::extract(
            &staged,
            payload,
            plan.wrapper.as_deref(),
            &inventory,
            crate::services::packages::archive::ArchiveLimits::default(),
        )
        .map_err(|error| Failure::Known(error.code.to_owned()))
    })
    .await
}

pub(super) async fn stage_and_publish(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &InstallPlan,
) -> Result<(), Failure> {
    let staged = paths.staging_root(&plan.intake_key).join("input");
    let info = appimage::inspect(&staged).map_err(image_apply_failure)?;
    let icon = info.icon.filter(|bytes| bytes.len() <= ICON_LIMIT);
    let inventory = inventory_json(&plan.source_sha256, plan.source_size);
    let spec = PublishSpec {
        installation_key: &plan.installation_key,
        operation_key: &plan.operation_key,
        provider: PROVIDER,
        profile: PROFILE,
        native_id: &plan.native_id,
        version: &plan.version,
        arch: &plan.arch,
        channel: &plan.channel,
        display_name: &plan.display_name,
        source_label: &plan.source_label,
        source_key: plan.source_key.as_deref(),
        artifact_pin: &plan.source_sha256,
        entry: ENTRY,
        working_dir: None,
        inventory_bytes: inventory.as_bytes(),
        icon: icon.as_deref(),
    };
    publish_portable(paths, applications, spec, |payload| {
        let digest = copy_and_hash(&staged, &payload.join("app.AppImage"))?;
        if digest != plan.source_sha256 {
            return Err(Failure::Known("input_changed".to_owned()));
        }
        set_mode(&payload.join("app.AppImage"), 0o500).map_err(io_failure)
    })
    .await
}

pub(super) struct PublishSpec<'a> {
    pub(super) installation_key: &'a str,
    pub(super) operation_key: &'a str,
    pub(super) provider: &'a str,
    pub(super) profile: &'a str,
    pub(super) native_id: &'a str,
    pub(super) version: &'a str,
    pub(super) arch: &'a str,
    pub(super) channel: &'a str,
    pub(super) display_name: &'a str,
    pub(super) source_label: &'a str,
    pub(super) source_key: Option<&'a str>,
    pub(super) artifact_pin: &'a str,
    pub(super) entry: &'a str,
    pub(super) working_dir: Option<&'a str>,
    pub(super) inventory_bytes: &'a [u8],
    pub(super) icon: Option<&'a [u8]>,
}

pub(super) async fn publish_portable<F>(
    paths: &DesktopPaths,
    applications: &Path,
    spec: PublishSpec<'_>,
    populate: F,
) -> Result<(), Failure>
where
    F: FnOnce(&Path) -> Result<(), Failure>,
{
    discard_portable_entry(paths, spec.operation_key);
    let entry_dir = paths.staging_root(spec.operation_key).join("entry");
    let payload = entry_dir.join("payload");
    fs::create_dir_all(&payload).map_err(io_failure)?;
    set_mode(&entry_dir, 0o700).map_err(io_failure)?;
    set_mode(&payload, 0o700).map_err(io_failure)?;
    populate(&payload)?;

    if let Some(icon) = spec.icon {
        write_private(&entry_dir.join("icon.png"), icon, 0o600)?;
    }
    let app_dir = paths.app_dir(spec.installation_key);
    let manager = manager_executable();
    let icon_field = if spec.icon.is_some() {
        app_dir.join("icon.png").to_string_lossy().into_owned()
    } else {
        GENERIC_ICON.to_owned()
    };
    let entry_text = desktop_entry(spec.display_name, &manager, spec.installation_key, &icon_field, None)?;
    write_private(&entry_dir.join("launch.desktop"), entry_text.as_bytes(), 0o600)?;
    write_private(&entry_dir.join("inventory.json"), spec.inventory_bytes, 0o600)?;
    let inventory_digest = sha256_hex(spec.inventory_bytes);

    let export_name = export_name(spec.installation_key);
    let export_digest = sha256_hex(entry_text.as_bytes());
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: spec.installation_key.to_owned(),
        operation_key: spec.operation_key.to_owned(),
        generation: 1,
        provider: spec.provider.to_owned(),
        profile: spec.profile.to_owned(),
        identity: ReceiptIdentity {
            native_id: spec.native_id.to_owned(),
            version: spec.version.to_owned(),
            arch: spec.arch.to_owned(),
            channel: spec.channel.to_owned(),
        },
        origin: ReceiptOrigin {
            kind: if spec.source_key.is_some() { "source" } else { "file" }.to_owned(),
            label: spec.source_label.to_owned(),
            source_key: spec.source_key.map(str::to_owned),
        },
        artifact_pin: spec.artifact_pin.to_owned(),
        inventory_digest: Some(inventory_digest),
        locator: crate::services::library::Locator::Portable {
            entry: spec.entry.to_owned(),
            working_dir: spec.working_dir.map(str::to_owned),
        },
        exports: vec![ReceiptExport {
            kind: "desktop".to_owned(),
            name: export_name.clone(),
            digest: export_digest,
        }],
    };
    write_receipt_in(&entry_dir, &receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    sync_dir(&entry_dir).map_err(io_failure)?;
    sync_dir(&payload).map_err(io_failure)?;
    verify_inventory(&entry_dir, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;

    rename_no_replace(&entry_dir, &app_dir).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Failure::Known("already_installed".to_owned())
        } else {
            Failure::Known(format!("publish:{error}"))
        }
    })?;
    sync_dir(&paths.apps).map_err(io_failure)?;
    publish_export(applications, &export_name, entry_text.as_bytes()).await
}

pub(super) async fn complete_publication(
    paths: &DesktopPaths,
    installation_key: &str,
    operation_key: &str,
) -> Result<(), Failure> {
    let app_dir = paths.app_dir(installation_key);
    let (bytes, receipt) = read_receipt_in(&app_dir).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    if receipt.installation_key != installation_key || receipt.operation_key != operation_key {
        return Err(Failure::Known("receipt_mismatch".to_owned()));
    }
    let digest = receipt_digest(&receipt).map_err(|error| Failure::Known(format!("receipt:{error}")))?;
    verify_inventory(&app_dir, &receipt).map_err(|code| Failure::Known(code.to_owned()))?;
    let entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return Err(Failure::Known("invalid_locator".to_owned())),
    };
    require_executable(&app_dir.join(entry))?;
    let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
    let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;

    let installation_key = installation_key.to_owned();
    let updated = db::query!(
        "UPDATE installations SET state = 'installed', revision = CASE WHEN state = 'pending' THEN revision + 1 ELSE revision END,
         locator_json = {locator_json}, receipt_json = {receipt_json}, receipt_digest = {digest},
         installed_at = COALESCE(installed_at, CURRENT_TIMESTAMP), last_observed_at = CURRENT_TIMESTAMP,
         problem_code = NULL, updated_at = CURRENT_TIMESTAMP
         WHERE public_key = {installation_key} AND state IN ('pending','installed')"
    )
    .update()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("not_installed".to_owned()));
    }
    discard_portable_entry(paths, operation_key);
    Ok(())
}

pub(super) fn discard_portable_entry(paths: &DesktopPaths, operation_key: &str) {
    let staging = paths.staging_root(operation_key);
    let _ = fs::remove_dir_all(staging.join("entry"));
    let _ = fs::remove_dir(staging);
}

pub(super) async fn apply_check(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &CheckPlan,
) -> Result<Observation, Failure> {
    let installation_key = plan.installation_key.clone();
    let _lock =
        crate::services::library::app_lock(paths, &installation_key, true, false).map_err(|error| match error {
            crate::services::library::LibraryError::InUse => Failure::Known("in_use".to_owned()),
            other => Failure::Known(format!("lock_failed:{other}")),
        })?;
    let installation = load_installation(&installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.revision != plan.revision {
        return Err(Failure::Known("changed".to_owned()));
    }
    let observation = inspect_copy(paths, applications, &installation_key, &installation);
    match observation {
        CopyState::Exact => {
            db::query!(
                "UPDATE installations SET state = 'installed',
                 revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
                 problem_code = NULL, last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(Observation::Exact)
        }
        CopyState::MissingExport(exports) => {
            let receipt =
                parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
            let launcher = fs::read(paths.app_dir(&installation_key).join("launch.desktop"))
                .map_err(|_| Failure::Known("missing_launcher".to_owned()))?;
            for name in exports {
                let expected = receipt
                    .exports
                    .iter()
                    .find(|export| export.name == name)
                    .ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
                if sha256_hex(&launcher) != expected.digest {
                    return Err(Failure::Known("changed_launcher".to_owned()));
                }
                publish_export(applications, &name, &launcher).await?;
            }
            db::query!(
                "UPDATE installations SET state = 'installed', problem_code = NULL,
                 revision = CASE WHEN state <> 'installed' OR problem_code IS NOT NULL THEN revision + 1 ELSE revision END,
                 last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(Observation::Exact)
        }
        CopyState::Absent(code) | CopyState::Drift(code) | CopyState::Unavailable(code) => {
            db::query!(
                "UPDATE installations SET state = 'needs_repair', problem_code = {code}, revision = revision + 1,
                 last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {installation_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            Ok(match observation {
                CopyState::Absent(_) => Observation::Absent,
                CopyState::Unavailable(_) => Observation::Unknown,
                _ => Observation::Different,
            })
        }
    }
}

pub(super) async fn observe_install_key(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    operation_key: &str,
) -> Observation {
    let Ok(Some(installation)) = load_installation(installation_key).await else {
        return Observation::Unknown;
    };
    if installation.state == "removed" {
        return Observation::Absent;
    }
    if !paths.app_dir(installation_key).exists() {
        return Observation::Absent;
    }
    if installation.state == "pending" {
        return verify_published(paths, applications, installation_key, operation_key)
            .map_or(Observation::Different, |()| Observation::Exact);
    }
    verify_installed_files(paths, applications, installation_key, &installation)
        .await
        .map_or(Observation::Different, |()| Observation::Exact)
}

/// Verify a freshly published entry before the SQL row is finished.
pub(super) fn verify_published(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    operation_key: &str,
) -> Result<(), &'static str> {
    let app_dir = paths.app_dir(installation_key);
    let (_, receipt) = read_receipt_in(&app_dir).map_err(|_| "missing_receipt")?;
    if receipt.installation_key != installation_key || receipt.operation_key != operation_key {
        return Err("receipt_mismatch");
    }
    let entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return Err("invalid_locator"),
    };
    if !entry.starts_with("payload/") || !safe_relative(entry) {
        return Err("invalid_locator");
    }
    verify_inventory(&app_dir, &receipt)?;
    require_executable(&app_dir.join(entry)).map_err(|_| "not_executable")?;
    if !export_paths(applications, &receipt)
        .is_ok_and(|paths| !paths.is_empty() && paths.iter().all(|path| path.is_file()))
    {
        return Err("missing_export");
    }
    Ok(())
}

pub(super) enum CopyState {
    Exact,
    MissingExport(Vec<String>),
    Absent(&'static str),
    Drift(&'static str),
    Unavailable(&'static str),
}

pub(super) fn inspect_copy(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    installation: &Installation,
) -> CopyState {
    if !matches!(installation.provider.as_str(), PROVIDER | TAR_PROVIDER) {
        return CopyState::Unavailable("provider_unavailable");
    }
    if installation.state == "removed" {
        return CopyState::Absent("already_removed");
    }
    if parse_stored_receipt(installation).is_none() {
        return CopyState::Drift("invalid_receipt");
    }
    let Some(expected) = installation.receipt_digest.as_deref() else {
        return CopyState::Drift("invalid_receipt");
    };
    let app_dir = paths.app_dir(installation_key);
    if !app_dir.is_dir() {
        return CopyState::Absent("missing_entry");
    }
    let Ok((bytes, disk_receipt)) = read_receipt_in(&app_dir) else {
        return CopyState::Drift("missing_receipt");
    };
    if sha256_hex(&bytes) != expected || disk_receipt.installation_key != installation_key {
        return CopyState::Drift("receipt_changed");
    }
    let entry = match &disk_receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => entry,
        _ => return CopyState::Drift("invalid_locator"),
    };
    if !entry.starts_with("payload/") || !safe_relative(entry) {
        return CopyState::Drift("invalid_locator");
    }
    let payload = app_dir.join(entry);
    if !payload.is_file() {
        return CopyState::Absent("missing_entry");
    }
    if let Err(code) = verify_inventory(&app_dir, &disk_receipt) {
        return CopyState::Drift(code);
    }
    if require_executable(&payload).is_err() {
        return CopyState::Drift("not_executable");
    }

    let mut missing = Vec::new();
    for export in &disk_receipt.exports {
        let path = applications.join(&export.name);
        if !path.exists() {
            missing.push(export.name.clone());
            continue;
        }
        // An edited menu entry belongs to the user, so it is not a problem.
    }
    if !missing.is_empty() {
        let Some(launcher) = fs::read(app_dir.join("launch.desktop")).ok() else {
            return CopyState::Drift("missing_launcher");
        };
        let launcher_digest = sha256_hex(&launcher);
        if disk_receipt
            .exports
            .iter()
            .any(|export| missing.contains(&export.name) && export.digest != launcher_digest)
        {
            return CopyState::Drift("changed_launcher");
        }
        return CopyState::MissingExport(missing);
    }
    CopyState::Exact
}

pub(super) fn verify_inventory(app_dir: &Path, receipt: &Receipt) -> Result<(), &'static str> {
    let expected = receipt.inventory_digest.as_deref().ok_or("invalid_inventory")?;
    let bytes = fs::read(app_dir.join("inventory.json")).map_err(|_| "missing_inventory")?;
    if sha256_hex(&bytes) != expected {
        return Err("invalid_inventory");
    }
    let inventory = crate::services::packages::archive::Inventory::parse(&bytes).map_err(|_| "invalid_inventory")?;
    let locator_entry = match &receipt.locator {
        crate::services::library::Locator::Portable { entry, .. } => {
            entry.strip_prefix("payload/").unwrap_or(entry.as_str())
        }
        _ => return Err("invalid_locator"),
    };
    let mut expected_paths = std::collections::BTreeSet::new();
    for entry in &inventory.paths {
        let relative = entry.path.strip_prefix("payload/").unwrap_or(&entry.path);
        if !safe_relative(relative) {
            return Err("invalid_inventory");
        }
        expected_paths.insert(relative.to_owned());
        let path = app_dir.join("payload").join(relative);
        let metadata = fs::symlink_metadata(&path).map_err(|_| "missing_payload")?;
        if metadata.file_type().is_symlink() {
            return Err("inventory_changed");
        }
        match entry.kind {
            crate::services::packages::archive::EntryKind::Dir => {
                if !metadata.is_dir() {
                    return Err("inventory_changed");
                }
            }
            crate::services::packages::archive::EntryKind::File => {
                if !metadata.is_file() {
                    return Err("inventory_changed");
                }
                if metadata.len() != entry.bytes {
                    return Err(if entry.path == locator_entry {
                        "changed_payload"
                    } else {
                        "inventory_changed"
                    });
                }
                let digest = crate::services::library::sha256_file(&path).map_err(|_| "missing_payload")?;
                if Some(digest.as_str()) != entry.sha256.as_deref() {
                    return Err(if relative == locator_entry {
                        "changed_payload"
                    } else {
                        "inventory_changed"
                    });
                }
            }
        }
        if metadata.permissions().mode() & 0o777 != entry.mode {
            return Err("inventory_changed");
        }
    }

    let payload = app_dir.join("payload");
    let mut actual = std::collections::BTreeSet::new();
    collect_payload(&payload, "", &mut actual)?;
    if actual != expected_paths {
        return Err("inventory_changed");
    }
    Ok(())
}

pub(super) fn collect_payload(
    root: &Path,
    prefix: &str,
    found: &mut std::collections::BTreeSet<String>,
) -> Result<(), &'static str> {
    let entries = fs::read_dir(root).map_err(|_| "missing_payload")?;
    for entry in entries.filter_map(Result::ok) {
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| "missing_payload")?;
        if metadata.file_type().is_symlink() {
            return Err("inventory_changed");
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        found.insert(path.clone());
        if metadata.is_dir() {
            collect_payload(&entry.path(), &path, found)?;
        }
    }
    Ok(())
}

pub(super) fn tar_family_refusal(path: &Path, source_name: &str) -> Option<PlanFailure> {
    use crate::services::intake::{Family, refine_tar};
    match refine_tar(Family::Tar, path, source_name) {
        Family::Tar => None,
        Family::Xbps => Some(PlanFailure::new(
            "package_archive",
            "this is a Void Linux (XBPS) package, not a portable application",
        )),
        Family::Slackware => Some(PlanFailure::new(
            "package_archive",
            "this is a Slackware package, not a portable application",
        )),
        Family::Pacman => Some(PlanFailure::new(
            "package_archive",
            "this is an Arch package, not a portable application",
        )),
        Family::Aur => Some(PlanFailure::new(
            "package_archive",
            "this is an AUR source archive, not a portable application",
        )),
        Family::Apk => Some(PlanFailure::new(
            "package_archive",
            "this is an Alpine package, not a portable application",
        )),
        Family::FormatMismatch => Some(PlanFailure::new(
            "format_mismatch",
            "the archive compression does not match its name",
        )),
        Family::Ambiguous => Some(PlanFailure::new(
            "ambiguous_archive",
            "the archive has conflicting or incomplete package metadata",
        )),
        Family::Unreadable => Some(PlanFailure::new(
            "unreadable",
            "the archive could not be scanned safely",
        )),
        _ => Some(PlanFailure::new("unsupported_format", "this archive is not portable")),
    }
}

pub(super) fn image_failure(error: AppImageError) -> PlanFailure {
    PlanFailure::new(error.code, error.message)
}

pub(super) fn image_apply_failure(error: AppImageError) -> Failure {
    match error.code {
        "wrong_architecture" => Failure::Known("wrong_architecture".to_owned()),
        "unreadable" | "not_a_file" => Failure::Known("missing_input".to_owned()),
        _ => Failure::Known("invalid_layout".to_owned()),
    }
}

pub(super) fn fallback_name(source_name: &str) -> String {
    const SUFFIXES: [&str; 10] = [
        ".appimage",
        ".tar.gz",
        ".tgz",
        ".tar.xz",
        ".txz",
        ".tar.zst",
        ".tar.bz2",
        ".tbz2",
        ".tar",
        "",
    ];
    let lower = source_name.to_ascii_lowercase();
    let mut stem = source_name;
    for suffix in SUFFIXES {
        if !suffix.is_empty() && lower.ends_with(suffix) && source_name.len() >= suffix.len() {
            stem = &source_name[..source_name.len() - suffix.len()];
            break;
        }
    }
    let cleaned: String = stem
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "AppImage application".to_owned()
    } else {
        cleaned
    }
}

pub(super) fn inventory_json(payload_digest: &str, bytes: u64) -> String {
    let inventory = serde_json::json!({
        "version": 1,
        "paths": [{
            "path": "app.AppImage",
            "kind": "file",
            "mode": 0o500,
            "bytes": bytes,
            "sha256": payload_digest,
        }]
    });
    serde_json::to_string(&inventory).expect("inventory serializes")
}
