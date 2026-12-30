use super::*;

/// Export a managed desktop entry for a guest application and bind it into the receipt.
pub(super) async fn publish_guest_export(
    paths: &DesktopPaths,
    applications: &Path,
    installation_key: &str,
    desktop_path: Option<&str>,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation = load_installation(installation_key)
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?
        .ok_or_else(|| Failure::Known("unknown_installation".to_owned()))?;
    if installation.state != "installed" || installation.provider != guest::PROVIDER {
        return Ok(());
    }
    let mut receipt =
        parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
    let app_dir = paths.app_dir(installation_key);
    crate::services::library::ensure_private_dir(&app_dir)
        .map_err(|error| Failure::Known(format!("storage:{error}")))?;
    if receipt.exports.len() == 1 && receipt.exports[0].kind == "desktop" {
        let export = &receipt.exports[0];
        let launcher = fs::read(app_dir.join("launch.desktop")).ok();
        let exported = crate::services::library::sha256_file(&applications.join(&export.name)).ok();
        if launcher.as_deref().map(sha256_hex).as_deref() == Some(export.digest.as_str())
            && exported.as_deref() == Some(export.digest.as_str())
        {
            return Ok(());
        }
    }
    let mut mime_types: Option<String> = None;
    if let Some(desktop_path) = desktop_path.filter(|path| path.starts_with('/'))
        && let crate::services::library::Locator::Guest { image_id, .. } = &receipt.locator
        && let Ok(output) = guest::run_once(
            image_id,
            vec!["/bin/cat".to_owned(), desktop_path.to_owned()],
            std::time::Duration::from_secs(15),
        )
        .await
        && output.code == Some(0)
    {
        let mut values = Vec::new();
        for line in output.stdout.lines() {
            let Some(rest) = line.trim().strip_prefix("MimeType=") else {
                continue;
            };
            for item in rest.split(';') {
                let item = item.trim();
                if !item.is_empty()
                    && item.len() <= 128
                    && item
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '-' | '/'))
                    && !values.contains(&item.to_owned())
                {
                    values.push(item.to_owned());
                }
            }
        }
        if !values.is_empty() {
            mime_types = Some(format!("{};", values.join(";")));
        }
    }
    let entry_text = desktop_entry(
        &installation.display_name,
        &manager_executable(),
        installation_key,
        GENERIC_ICON,
        mime_types.as_deref(),
    )?;
    let launcher = app_dir.join("launch.desktop");
    let launcher_matches = fs::read(&launcher).is_ok_and(|bytes| bytes == entry_text.as_bytes());
    if !launcher_matches {
        let temp = app_dir.join(format!(".launch-{}.tmp", &generate_key()[..8]));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(io_failure)?;
        file.write_all(entry_text.as_bytes()).map_err(io_failure)?;
        file.sync_all().map_err(io_failure)?;
        drop(file);
        fs::rename(&temp, &launcher).map_err(io_failure)?;
        sync_dir(&app_dir).map_err(io_failure)?;
    }
    let name = export_name(installation_key);
    let digest = sha256_hex(entry_text.as_bytes());
    let export_path = applications.join(&name);
    if export_path.exists() {
        let observed = crate::services::library::sha256_file(&export_path)
            .map_err(|_| Failure::Known("invalid_export".to_owned()))?;
        if observed != digest {
            return Err(Failure::Known("changed_export".to_owned()));
        }
    } else {
        publish_export(applications, &name, entry_text.as_bytes()).await?;
    }
    let desired = ReceiptExport {
        kind: "desktop".to_owned(),
        name,
        digest,
    };
    if receipt.exports.len() != 1
        || receipt.exports[0].kind != desired.kind
        || receipt.exports[0].name != desired.name
        || receipt.exports[0].digest != desired.digest
    {
        receipt.exports = vec![desired.clone()];
        let bytes = crate::services::library::receipt_bytes(&receipt)
            .map_err(|error| Failure::Known(format!("receipt:{error}")))?;
        let receipt_digest_value = sha256_hex(&bytes);
        let temp = app_dir.join(format!(".manifest-{}.tmp", &generate_key()[..12]));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(io_failure)?;
        file.write_all(&bytes).map_err(io_failure)?;
        file.sync_all().map_err(io_failure)?;
        drop(file);
        fs::rename(&temp, app_dir.join("manifest.json")).map_err(io_failure)?;
        sync_dir(&app_dir).map_err(io_failure)?;
        let receipt_json = String::from_utf8(bytes).map_err(|_| Failure::Known("receipt_invalid".to_owned()))?;
        let locator_json =
            serde_json::to_string(&receipt.locator).map_err(|error| Failure::Unknown(error.to_string()))?;
        let installation_key = installation_key.to_owned();
        db::query!(
            "UPDATE installations SET receipt_json = {receipt_json}, receipt_digest = {receipt_digest_value},
             locator_json = {locator_json}, updated_at = CURRENT_TIMESTAMP
             WHERE public_key = {installation_key} AND state = 'installed'"
        )
        .update()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    }
    Ok(())
}

pub(super) async fn plan_guest_removal(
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
        version: installation.version.clone(),
        location_label: format!("guest image · {}", installation.channel),
        retained_data_label: "The private app home and the shared base layers are kept".to_owned(),
        exports: export_names(&receipt),
        observed_pin: Some(pin),
        required_acknowledgements: Vec::new(),
        effects: vec![
            "Remove exactly this derived guest image".to_owned(),
            "Remove the managed desktop menu entry".to_owned(),
            "Keep the shared base image, other installations and the private app home".to_owned(),
        ],
        warnings: Vec::new(),
    })
}

pub(super) async fn apply_guest_remove(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &RemovePlan,
) -> Result<(), Failure> {
    use crate::services::packages::guest;
    let installation = outside::load_unchanged(&plan.installation_key, plan.revision).await?;
    let receipt = parse_stored_receipt(&installation).ok_or_else(|| outside::known("invalid_receipt"))?;
    let crate::services::library::Locator::Guest { image_id, .. } = &receipt.locator else {
        return Err(outside::known("invalid_locator"));
    };
    outside::require_reviewed(plan, &receipt).await?;
    outside::begin_removing(&installation).await?;
    let log = |line: &str| crate::services::operation_log::append_line(&paths.data_dir, &plan.operation_key, line);
    log("AIO PAC Manager: stopping and removing the guest app container…");
    let removed = match guest::remove_app_container(&installation.public_key).await {
        Ok(()) => {
            log("AIO PAC Manager: removing the derived guest image…");
            guest::remove_image(image_id, &installation.public_key).await
        }
        failed => failed,
    };
    if let Err(error) = removed {
        outside::undo_removing(&installation).await;
        return Err(outside::known(error.code));
    }
    log("AIO PAC Manager: withdrawing desktop entries and the installation record…");
    outside::finish_record_removal(paths, applications, &installation, Some(&receipt)).await?;
    log("AIO PAC Manager: guest removal complete.");
    Ok(())
}

pub(super) async fn observe_guest_entry(
    image_id: &str,
    profile: &crate::services::packages::guest::GuestProfile,
    installation: &Installation,
    executable: &[String],
) -> bool {
    use crate::services::packages::{apk, apt, dnf, pacman, xbps};
    fn matches_version(
        version: &str,
        arch: &str,
        files: &[String],
        installation: &Installation,
        executable: &[String],
    ) -> bool {
        version == installation.version
            && arch == installation.arch
            && executable
                .first()
                .is_some_and(|path| files.iter().any(|file| file == path))
    }
    let executable = executable.to_vec();
    match profile.family.as_str() {
        "ubuntu" | "debian" => match apt::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.architecture,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        "fedora" => match dnf::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => {
                let version = match observed.epoch {
                    Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                    None => format!("{}-{}", observed.version, observed.release),
                };
                matches_version(&version, &observed.arch, &observed.files, installation, &executable)
            }
            Err(_) => false,
        },
        "arch" => match pacman::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => {
                let version = match observed.epoch {
                    Some(epoch) => format!("{epoch}:{}-{}", observed.version, observed.release),
                    None => format!("{}-{}", observed.version, observed.release),
                };
                matches_version(&version, &observed.arch, &observed.files, installation, &executable)
            }
            Err(_) => false,
        },
        "alpine" => match apk::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.arch,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        "void" => match xbps::observe_image(image_id, &installation.native_id).await {
            Ok(observed) => matches_version(
                &observed.version,
                &observed.arch,
                &observed.files,
                installation,
                &executable,
            ),
            Err(_) => false,
        },
        _ => false,
    }
}

pub(super) async fn plan_guest_check(
    paths: &DesktopPaths,
    applications: &Path,
    installation: &Installation,
) -> Result<CheckPlan, PlanFailure> {
    use crate::services::packages::guest;
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Err(PlanFailure::new("busy", "this installation is being changed right now"));
    }
    let Some(receipt) = parse_stored_receipt(installation) else {
        return Ok(outside::damaged_record(installation));
    };
    let crate::services::library::Locator::Guest {
        image_id,
        profile_digest,
        executable,
        ..
    } = &receipt.locator
    else {
        return Err(PlanFailure::new(
            "invalid_locator",
            "the recorded entry is not a guest image",
        ));
    };
    let mut status = "exact".to_owned();
    let mut problem_code = None;
    let mut warnings = Vec::new();
    let mut missing_exports = Vec::new();
    match outside::observe_record(&receipt).await {
        Observed::Exact | Observed::Updated(_) => {
            // An app from an older profile version is still removable, so it is not a problem here.
            if let Some(profile) = guest::profile_by_digest(profile_digest)
                && !observe_guest_entry(image_id, profile, installation, executable).await
            {
                status = "needs_repair".to_owned();
                problem_code = Some("missing_entry".to_owned());
                warnings.push("The recorded executable is no longer present in the guest image.".to_owned());
            }
        }
        Observed::Absent(code) | Observed::Different(code) => {
            status = "needs_repair".to_owned();
            problem_code = Some(code.to_owned());
            warnings.push("The container image of this app is missing. You can remove its record next.".to_owned());
        }
        Observed::Unavailable(code) => {
            status = "unavailable".to_owned();
            problem_code = Some(code.to_owned());
            warnings.push("Podman did not answer. Nothing will be changed. Try again later.".to_owned());
        }
    }
    if status == "exact" {
        for export in &receipt.exports {
            if !applications.join(&export.name).exists() {
                missing_exports.push(export.name.clone());
            }
        }
        if !missing_exports.is_empty() {
            let launcher_ok =
                fs::read(paths.app_dir(&installation.public_key).join("launch.desktop")).is_ok_and(|bytes| {
                    let digest = sha256_hex(&bytes);
                    missing_exports.iter().all(|name| {
                        receipt
                            .exports
                            .iter()
                            .any(|export| &export.name == name && export.digest == digest)
                    })
                });
            if launcher_ok {
                status = "needs_repair".to_owned();
                problem_code = Some("missing_export".to_owned());
                warnings.push("The managed desktop menu entry is missing and can be republished.".to_owned());
            } else {
                missing_exports.clear();
                status = "needs_repair".to_owned();
                problem_code = Some("missing_entry".to_owned());
                warnings.push("The managed launcher metadata is missing.".to_owned());
            }
        }
    }
    Ok(CheckPlan {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
        display_name: installation.display_name.clone(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        status,
        problem_code,
        missing_exports,
        effects: vec![
            "Read the guest image, installed package database and desktop entry without changing them".to_owned(),
        ],
        warnings,
        mode: None,
        accepted_digest: None,
        required_acknowledgements: Vec::new(),
    })
}

pub(super) async fn apply_guest_check(
    paths: &DesktopPaths,
    applications: &Path,
    plan: &CheckPlan,
) -> Result<Observation, Failure> {
    let installation = outside::load_unchanged(&plan.installation_key, plan.revision).await?;
    let check = plan_guest_check(paths, applications, &installation)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if check.status == "exact" {
        outside::mark_installed(&installation).await?;
        return Ok(Observation::Exact);
    }
    if check.status == "unavailable" {
        return Ok(Observation::Unknown);
    }
    if check.problem_code.as_deref() == Some("missing_export") && !check.missing_exports.is_empty() {
        let receipt =
            parse_stored_receipt(&installation).ok_or_else(|| Failure::Known("invalid_receipt".to_owned()))?;
        let launcher = fs::read(paths.app_dir(&installation.public_key).join("launch.desktop"))
            .map_err(|_| Failure::Known("missing_launcher".to_owned()))?;
        for name in check.missing_exports {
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
        outside::mark_installed(&installation).await?;
        return Ok(Observation::Exact);
    }
    let code = check.problem_code.unwrap_or_else(|| "needs_repair".to_owned());
    outside::mark_problem(&installation, &code).await?;
    Ok(Observation::Different)
}
