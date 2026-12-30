use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeProvenance {
    pub pkgbase: String,
    pub version: String,
    pub graph_digest: String,
    pub snapshot_sha256: String,
    pub output_sha256: String,
    pub build_seconds_millis: u64,
    pub peak_memory_bytes: Option<u64>,
    pub builder_image: String,
    pub builder_digest: String,
    pub source_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipePlan {
    pub installation_key: String,
    pub operation_key: String,
    pub recipe_key: Option<String>,
    pub intake_key: Option<String>,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub generation: Option<String>,
    pub pkgbase: String,
    pub version: String,
    pub outputs: Vec<String>,
    pub selected_output: Option<String>,
    pub arch: String,
    pub maintainer: String,
    pub status: String,
    pub files: Vec<crate::services::packages::aur::RecipeFile>,
    pub sources: Vec<crate::services::packages::aur::RecipeSource>,
    pub depends: Vec<String>,
    pub makedepends: Vec<String>,
    pub checkdepends: Vec<String>,
    pub official_dependencies: Vec<String>,
    pub aur_dependencies: Vec<String>,
    pub snapshot_sha256: String,
    pub graph_digest: String,
    pub builder_image: String,
    pub builder_digest: String,
    pub memory_limit_mb: u64,
    pub cpus: u32,
    pub pids_limit: u32,
    pub build_timeout_seconds: u64,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

pub(super) async fn aur_source(
    intent: &Intent,
) -> Result<Option<(crate::services::packages::aur::NormalizedAurSource, String, i64)>, PlanFailure> {
    let Some(source_key) = intent.source_key.as_deref() else {
        return Ok(None);
    };
    let source = crate::models::Source::query()
        .filter(crate::models::Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(database_failure)?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the AUR source no longer exists"))?;
    if source.kind != crate::services::sources::KIND_AUR || !source.enabled || source.retired_at.is_some() {
        return Err(PlanFailure::new("source_disabled", "the AUR source is unavailable"));
    }
    if let Some(revision) = intent.source_revision
        && revision != source.revision
    {
        return Err(PlanFailure::new("stale", "the AUR source changed; refresh the recipes"));
    }
    let definition = crate::services::sources::normalize(&crate::services::sources::definition_from_row(&source))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let normalized = crate::services::sources::aur_definition(&definition);
    Ok(Some((normalized, source.public_key, source.revision)))
}

pub(super) async fn load_recipe_snapshot(
    paths: &DesktopPaths,
    intent: &Intent,
) -> Result<
    (
        crate::services::packages::aur::RecipeSnapshot,
        Option<crate::services::packages::aur::AurRecipeEntry>,
        Option<String>,
        Option<i64>,
        crate::services::packages::aur::AurIndex,
    ),
    PlanFailure,
> {
    use crate::services::packages::aur;
    if let Some(intake_key) = intent.intake_key.as_deref() {
        let staged = paths.staging_root(intake_key).join("input");
        verify_staged_file(&staged)?;
        let metadata = fs::metadata(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        if metadata.len() > 8 * 1024 * 1024 {
            return Err(PlanFailure::new("invalid_snapshot", "the AUR snapshot is too large"));
        }
        let bytes = fs::read(&staged).map_err(|error| PlanFailure::new("unreadable", error.to_string()))?;
        let recipe = aur::inspect_snapshot(&bytes, intent.source_sha256.as_deref())
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        return Ok((
            recipe,
            None,
            None,
            None,
            aur::AurIndex {
                entries: Vec::new(),
                digest: String::new(),
                snapshot: String::new(),
            },
        ));
    }
    let recipe_key = intent
        .recipe_key
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the recipe source is missing"))?;
    let generation = intent
        .generation
        .as_deref()
        .ok_or_else(|| PlanFailure::new("invalid_request", "the recipe generation is missing"))?;
    let row = crate::services::catalog::visible_recipe(recipe_key, generation)
        .await
        .map_err(|error| PlanFailure::new("database", error.to_string()))?
        .ok_or_else(|| PlanFailure::new("unknown_recipe", "the recipe is no longer current"))?;
    if intent.source_revision != Some(row.source_revision) {
        return Err(PlanFailure::new("stale", "the AUR source changed; refresh the recipes"));
    }
    let (source, source_key, source_revision) = aur_source(intent)
        .await?
        .ok_or_else(|| PlanFailure::new("unknown_source", "the AUR source is missing"))?;
    let index = aur::sync_index(&source)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let entry = index
        .entries
        .iter()
        .find(|entry| entry.pkgbase == row.pkgbase && entry.version == row.version)
        .cloned()
        .ok_or_else(|| PlanFailure::new("stale", "the AUR recipe is no longer in the metadata index"))?;
    let bytes = aur::fetch_snapshot(&source, &entry)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let recipe = aur::inspect_snapshot(&bytes, Some(&entry.snapshot_sha256))
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    if recipe.pkgbase != entry.pkgbase
        || recipe.version != entry.version
        || recipe.outputs != entry.outputs
        || recipe.depends != entry.depends
        || recipe.makedepends != entry.makedepends
        || recipe.checkdepends != entry.checkdepends
    {
        return Err(PlanFailure::new(
            "recipe_changed",
            "the AUR snapshot no longer matches its published metadata",
        ));
    }
    Ok((recipe, Some(entry), Some(source_key), Some(source_revision), index))
}

pub(super) async fn recipe_slot_conflict(outputs: &[String]) -> Result<(), PlanFailure> {
    for output in outputs {
        if let Some(installation) = Installation::query()
            .filter(Installation::native_id.eq(output))
            .filter(Installation::state.ne("removed"))
            .first()
            .await
            .map_err(database_failure)?
        {
            return Err(PlanFailure::new(
                "slot_in_use",
                format!(
                    "the pacman slot for {output} is already owned by {}",
                    installation.display_name
                ),
            ));
        }
    }
    Ok(())
}

pub async fn plan_recipe_install(
    paths: &DesktopPaths,
    operation_key: &str,
    intent: &Intent,
) -> Result<RecipePlan, PlanFailure> {
    use crate::services::packages::aur;
    let installation_key = intent
        .installation_key
        .clone()
        .filter(|key| require_key(key).is_ok())
        .unwrap_or_else(generate_key);
    let (recipe, entry, source_key, source_revision, index) = load_recipe_snapshot(paths, intent).await?;
    let status = entry
        .as_ref()
        .map(|entry| entry.status.clone())
        .unwrap_or_else(|| "active".to_owned());
    if status != "active" {
        return Err(PlanFailure::new("recipe_inactive", "this AUR recipe is not active"));
    }
    if !recipe.arch.iter().any(|arch| arch == "x86_64" || arch == "any") {
        return Err(PlanFailure::new(
            "incompatible_arch",
            "the AUR recipe does not target x86_64 or any",
        ));
    }
    if let Some(cycle) = aur::dependency_cycle(&index.entries, &recipe.pkgbase) {
        return Err(PlanFailure::new(
            "dependency_cycle",
            format!("the AUR dependency graph is cyclic: {}", cycle.join(" -> ")),
        ));
    }
    let target = crate::services::packages::pacman::profile();
    let aur_dependencies = if index.entries.is_empty() {
        Vec::new()
    } else {
        aur::aur_dependencies(&index.entries, entry.as_ref().expect("catalog entries have metadata"))
    };
    if !aur_dependencies.is_empty() {
        let installed = aur::installed_names(&target.verified_test_image_digest)
            .await
            .map_err(|error| PlanFailure::new(error.code, error.message))?;
        let missing: Vec<String> = aur_dependencies
            .into_iter()
            .filter(|name| !installed.contains(name))
            .collect();
        if !missing.is_empty() {
            return Err(PlanFailure::new(
                "unsupported_dependency",
                format!(
                    "recursive AUR-only dependencies are not built silently: {}",
                    missing.join(", ")
                ),
            ));
        }
    }
    let builder = aur::verify_builder()
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    aur::check_dependencies(&target.verified_test_image_digest, "Arch runtime", &recipe.depends)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    let build_dependencies: Vec<String> = recipe
        .makedepends
        .iter()
        .chain(recipe.checkdepends.iter())
        .cloned()
        .collect();
    aur::check_dependencies(&builder.id, "disposable builder", &build_dependencies)
        .await
        .map_err(|error| PlanFailure::new(error.code, error.message))?;
    recipe_slot_conflict(&recipe.outputs).await?;
    let selected_output = intent
        .choice
        .clone()
        .or_else(|| (recipe.outputs.len() == 1).then(|| recipe.outputs[0].clone()));
    if let Some(output) = selected_output.as_deref()
        && recipe.selected_output(output).is_none()
    {
        return Err(PlanFailure::new(
            "invalid_choice",
            "the selected AUR output is not in the reviewed recipe",
        ));
    }
    let maintainer = entry.as_ref().map(|entry| entry.maintainer.clone()).unwrap_or_default();
    let display = selected_output.clone().unwrap_or_else(|| recipe.pkgbase.clone());
    Ok(RecipePlan {
        installation_key,
        operation_key: operation_key.to_owned(),
        recipe_key: intent.recipe_key.clone(),
        intake_key: intent.intake_key.clone(),
        source_key,
        source_revision,
        generation: intent.generation.clone(),
        pkgbase: recipe.pkgbase.clone(),
        version: recipe.version.clone(),
        outputs: recipe.outputs.clone(),
        selected_output,
        arch: if recipe.arch.iter().any(|arch| arch == "x86_64") {
            "x86_64"
        } else {
            "any"
        }
        .to_owned(),
        maintainer,
        status,
        files: recipe.files.clone(),
        sources: recipe.sources.clone(),
        depends: recipe.depends.clone(),
        makedepends: recipe.makedepends.clone(),
        checkdepends: recipe.checkdepends.clone(),
        official_dependencies: recipe.depends.clone(),
        aur_dependencies: Vec::new(),
        snapshot_sha256: recipe.snapshot_sha256.clone(),
        graph_digest: recipe.graph_digest.clone(),
        builder_image: aur::BUILDER_IMAGE.to_owned(),
        builder_digest: aur::BUILDER_IMAGE_DIGEST.to_owned(),
        memory_limit_mb: aur::BUILDER_MEMORY_MB,
        cpus: aur::BUILDER_CPUS,
        pids_limit: aur::BUILDER_PIDS,
        build_timeout_seconds: aur::BUILDER_TIMEOUT_SECONDS,
        effects: vec![
            format!("Build {display} only inside the disposable unprivileged Arch builder"),
            "Reject any output whose name, version, architecture or dependency set changed".to_owned(),
            "Install the checked output through the shared Arch installer and keep recipe provenance".to_owned(),
        ],
        warnings: vec![
            "AUR is a recipe source, not a binary repository. Review every file and source pin.".to_owned(),
            "The builder has no network, display, host home or container-engine socket.".to_owned(),
        ],
    })
}

pub async fn apply_recipe_install(paths: &DesktopPaths, plan: &RecipePlan) -> Result<(), Failure> {
    use crate::services::packages::aur;
    let selected = plan
        .selected_output
        .as_deref()
        .ok_or_else(|| Failure::Known("invalid_plan".to_owned()))?;
    let intent = Intent {
        source_key: plan.source_key.clone(),
        source_revision: plan.source_revision,
        recipe_key: plan.recipe_key.clone(),
        intake_key: plan.intake_key.clone(),
        generation: plan.generation.clone(),
        choice: Some(selected.to_owned()),
        ..Intent::default()
    };
    let (recipe, _, _, _, _) = load_recipe_snapshot(paths, &intent)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if recipe.graph_digest != plan.graph_digest {
        return Err(Failure::Known("recipe_changed".to_owned()));
    }
    recipe_slot_conflict(&recipe.outputs)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let profiles = crate::services::packages::guest::arch_profile();
    let scratch = paths.staging_root(&plan.operation_key).join("builder");
    if scratch.exists() {
        let _ = fs::remove_dir_all(&scratch);
    }
    fs::create_dir_all(&scratch).map_err(|error| Failure::Known(format!("storage:{error}")))?;
    for (path, bytes) in recipe.raw_files.iter() {
        let target = scratch.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| Failure::Known(format!("storage:{error}")))?;
        }
        if path.contains("..") || target.strip_prefix(&scratch).is_err() {
            let _ = fs::remove_dir_all(&scratch);
            return Err(Failure::Known("invalid_snapshot".to_owned()));
        }
        fs::write(&target, bytes).map_err(|error| Failure::Known(format!("storage:{error}")))?;
    }
    let built = aur::build_recipe(
        profiles,
        &plan.operation_key,
        &plan.installation_key,
        &scratch,
        &recipe,
        selected,
    )
    .await;
    let built = match built {
        Ok(built) => built,
        Err(error) => {
            let _ = fs::remove_dir_all(&scratch);
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let output_intake = generate_key();
    let output_dir = paths.staging_root(&output_intake);
    fs::create_dir_all(&output_dir).map_err(|error| {
        let _ = fs::remove_dir_all(&scratch);
        Failure::Known(format!("storage:{error}"))
    })?;
    let output_path = output_dir.join("input");
    fs::copy(&built.output_path, &output_path).map_err(|error| {
        let _ = fs::remove_dir_all(&scratch);
        Failure::Known(format!("storage:{error}"))
    })?;
    let output_sha256 = built.output_sha256.clone();
    let pacman_intent = Intent {
        marker: "aur".to_owned(),
        provider: Some("pacman".to_owned()),
        intake_key: Some(output_intake),
        source_name: Some(format!("{selected}-{}.pkg.tar.zst", plan.version)),
        source_sha256: Some(output_sha256.clone()),
        installation_key: Some(plan.installation_key.clone()),
        ..Intent::default()
    };
    let mut pacman_plan = plan_pacman_install(paths, &plan.operation_key, &pacman_intent)
        .await
        .map_err(|error| {
            let _ = fs::remove_dir_all(&scratch);
            Failure::Known(error.code.to_owned())
        })?;
    if pacman_plan.native_id != selected || pacman_plan.version != plan.version || pacman_plan.arch != plan.arch {
        let _ = fs::remove_dir_all(&scratch);
        return Err(Failure::Known("output_changed".to_owned()));
    }
    pacman_plan.trust = crate::services::packages::pacman::TRUST_AUR.to_owned();
    pacman_plan.source_label = format!("AUR {}", plan.pkgbase);
    pacman_plan.source_key = None;
    pacman_plan.source_revision = None;
    pacman_plan.offer_key = None;
    pacman_plan.offer_generation = None;
    pacman_plan.recipe = Some(RecipeProvenance {
        pkgbase: plan.pkgbase.clone(),
        version: plan.version.clone(),
        graph_digest: plan.graph_digest.clone(),
        snapshot_sha256: plan.snapshot_sha256.clone(),
        output_sha256,
        build_seconds_millis: (built.build_seconds * 1000.0).round() as u64,
        peak_memory_bytes: built.peak_memory_bytes,
        builder_image: aur::BUILDER_IMAGE.to_owned(),
        builder_digest: aur::BUILDER_IMAGE_DIGEST.to_owned(),
        source_key: plan.source_key.clone(),
    });
    let applied = apply_pacman_install(paths, &pacman_plan).await;
    let _ = fs::remove_dir_all(&scratch);
    applied
}

pub async fn observe_recipe_install(plan: &RecipePlan) -> Observation {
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
    let crate::services::library::Locator::Guest {
        image_id,
        recipe_digest,
        ..
    } = receipt.locator
    else {
        return Observation::Different;
    };
    if recipe_digest.as_deref() != Some(plan.graph_digest.as_str()) {
        return Observation::Different;
    }
    match crate::services::packages::pacman::observe_image(
        &image_id,
        plan.selected_output.as_deref().unwrap_or(&plan.pkgbase),
    )
    .await
    {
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

pub async fn complete_recipe_install(plan: &RecipePlan) -> Result<(), Failure> {
    let installation = load_installation(&plan.installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state == "installed" {
        return Ok(());
    }
    Err(Failure::Known("not_published".to_owned()))
}
