use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use app::services::packages::apt::{self, AptDefinition, AptOptions, AptVerification};
use tempfile::tempdir;

fn tar_gz(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        for (path, bytes, mode) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(*mode);
            header.set_cksum();
            builder.append_data(&mut header, path, *bytes).unwrap();
        }
        builder.finish().unwrap();
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn ar_member(name: &str, data: &[u8]) -> Vec<u8> {
    let mut header = vec![b' '; 60];
    let mut field = |offset: usize, len: usize, value: &str| {
        let bytes = value.as_bytes();
        header[offset..offset + bytes.len().min(len)].copy_from_slice(&bytes[..bytes.len().min(len)]);
    };
    field(0, 16, &format!("{name}/"));
    field(16, 12, "0");
    field(28, 6, "0");
    field(34, 6, "0");
    field(40, 8, "100644");
    field(48, 10, &data.len().to_string());
    header[58..60].copy_from_slice(b"`\n");
    let mut out = header;
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(b'\n');
    }
    out
}

fn write_deb(path: &Path, package: &str, version: &str, arch: &str, depends: &str) {
    let control = format!(
        "Package: {package}\nVersion: {version}\nArchitecture: {arch}\nMaintainer: Fixture <fixture@example.invalid>\nInstalled-Size: 12\nDepends: {depends}\nDescription: Fixture clock\n A test package.\n"
    );
    let control_tar = tar_gz(&[("./control", control.as_bytes(), 0o644)]);
    let data_tar = tar_gz(&[
        ("./usr/bin/desk-clock", b"#!/bin/sh\nexit 0\n", 0o755),
        (
            "./usr/share/applications/desk-clock.desktop",
            b"[Desktop Entry]\nName=Desk Clock\nExec=desk-clock\nType=Application\n",
            0o644,
        ),
    ]);
    let mut bytes = b"!<arch>\n".to_vec();
    bytes.extend(ar_member("debian-binary", b"2.0\n"));
    bytes.extend(ar_member("control.tar.gz", &control_tar));
    bytes.extend(ar_member("data.tar.gz", &data_tar));
    fs::write(path, bytes).unwrap();
}

fn accepted_definition() -> AptDefinition {
    AptDefinition {
        kind: "apt".to_owned(),
        profile: "debian".to_owned(),
        label: "Debian main".to_owned(),
        enabled: true,
        base_url: "https://deb.debian.org/debian".to_owned(),
        verification: AptVerification {
            scheme: "profile".to_owned(),
            key_id: "debian-archive".to_owned(),
            public_key: "fixture-key".to_owned(),
        },
        options: AptOptions {
            suite: "trixie".to_owned(),
            components: vec!["main".to_owned()],
            architectures: vec!["amd64".to_owned()],
        },
    }
}

#[test]
fn a_deb_control_member_is_read_without_extracting_the_payload() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("desk-clock_1:1.2.3-1_amd64.deb");
    write_deb(
        &path,
        "desk-clock",
        "1:1.2.3-1",
        "amd64",
        "libc6 (>= 2.34), zenity | kdialog",
    );
    let package = apt::inspect(&path).unwrap();
    assert_eq!(package.package, "desk-clock");
    assert_eq!(package.version, "1:1.2.3-1");
    assert_eq!(package.epoch(), Some(1));
    assert_eq!(package.architecture, "amd64");
    assert_eq!(package.depends.len(), 2);
    assert_eq!(package.control_member, "control.tar.gz");
    assert_eq!(package.data_member, "data.tar.gz");
    assert!(package.sha256.len() == 64);
    assert_eq!(package.trust, apt::TRUST_LOCAL);
    assert_ne!(apt::TRUST_LOCAL, apt::TRUST_SIGNED_SUITE);
    assert!(package.compatible_with("amd64"));
    assert!(!package.compatible_with("arm64"));
}

#[test]
fn all_and_malformed_packages_are_handled_distinctly() {
    let temp = tempdir().unwrap();
    let all = temp.path().join("all.deb");
    write_deb(&all, "desk-clock", "2.0-1", "all", "");
    let package = apt::inspect(&all).unwrap();
    assert_eq!(package.architecture, "all");
    assert!(package.compatible_with("arm64"));

    let bad = temp.path().join("bad.deb");
    fs::write(&bad, b"not an ar").unwrap();
    assert_eq!(apt::inspect(&bad).unwrap_err().code, "invalid_ar");

    let missing = temp.path().join("missing.deb");
    let mut bytes = b"!<arch>\n".to_vec();
    bytes.extend(ar_member("debian-binary", b"2.0\n"));
    bytes.extend(ar_member("data.tar.gz", b"data"));
    fs::write(&missing, bytes).unwrap();
    assert_eq!(apt::inspect(&missing).unwrap_err().code, "missing_control");
}

#[test]
fn the_apt_source_emits_scoped_deb822_and_rejects_wrong_scope() {
    let definition = accepted_definition();
    let source = apt::normalize(&definition).unwrap();
    assert!(source.deb822.contains("Suites: trixie"));
    assert!(source.deb822.contains("Architectures: amd64"));
    assert!(
        source
            .deb822
            .contains("Signed-By: /home/ubuntu/aio/keyrings/debian-archive.asc")
    );
    assert!(source.base_url.ends_with('/'));
    let mut wrong = definition.clone();
    wrong.options.suite = "bookworm".to_owned();
    assert_eq!(apt::normalize(&wrong).unwrap_err().code, "wrong_suite");
    wrong.options.suite = "trixie".to_owned();
    wrong.options.architectures = vec!["riscv64".to_owned()];
    assert_eq!(apt::normalize(&wrong).unwrap_err().code, "invalid_architectures");
    wrong = definition;
    wrong.base_url = "http://deb.debian.org/debian".to_owned();
    assert_eq!(apt::normalize(&wrong).unwrap_err().code, "invalid_url");
}

fn ubuntu_definition() -> AptDefinition {
    AptDefinition {
        kind: "apt".to_owned(),
        profile: "ubuntu".to_owned(),
        label: "Ubuntu main".to_owned(),
        enabled: true,
        base_url: "https://archive.ubuntu.com/ubuntu".to_owned(),
        verification: AptVerification {
            scheme: "profile".to_owned(),
            key_id: "ubuntu-archive".to_owned(),
            public_key: "fixture-key".to_owned(),
        },
        options: AptOptions {
            suite: "noble".to_owned(),
            components: vec!["main".to_owned(), "universe".to_owned()],
            architectures: vec!["amd64".to_owned()],
        },
    }
}

#[allow(dead_code)]
fn fixture_path() -> PathBuf {
    PathBuf::from("desk-clock.deb")
}

#[test]
fn a_verified_packages_stanza_becomes_a_typed_offer() {
    let index = b"Package: desk-clock\nVersion: 1:1.2.3-1\nArchitecture: amd64\nFilename: pool/main/d/desk-clock/desk-clock_1.2.3-1_amd64.deb\nSize: 1120\nSHA256: 1111111111111111111111111111111111111111111111111111111111111111\nDepends: zenity, libc6 (>= 2.34)\nDescription: Desk clock\n A fixture.\n\n";
    let offers = apt::parse_packages(index).unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].package, "desk-clock");
    assert_eq!(offers[0].version, "1:1.2.3-1");
    assert_eq!(offers[0].depends.len(), 2);
    assert!(
        apt::parse_packages(b"Package: x\nVersion: 1\nArchitecture: amd64\nFilename: ../x\nSHA256: bad\nSize: 1\n")
            .is_err()
    );
}

#[test]
fn native_simulation_and_read_back_parsers_are_strict() {
    let plan = apt::parse_simulation(
        "Inst desk-clock (1:1.2.3-1 Fixture:1 [amd64])\n\
         Inst zenity (4.0.2-1 Debian:13.8/stable [amd64])\n\
         Remv base-files [13.8]\n\
         Conf desk-clock (1:1.2.3-1 Fixture:1 [amd64])\n",
    );
    assert_eq!(plan.install, vec!["desk-clock", "zenity"]);
    assert_eq!(plan.remove, vec!["base-files"]);
    assert!(!plan.approved(&["desk-clock".to_owned(), "zenity".to_owned()]));
    let plan = apt::parse_simulation("Inst desk-clock (1:1.2.3-1 Fixture:1 [amd64])\n");
    assert!(plan.approved(&["desk-clock".to_owned()]));

    let installed = apt::parse_installed("desk-clock|1:1.2.3-1|amd64|install ok installed\n").unwrap();
    assert_eq!(installed.package, "desk-clock");
    assert_eq!(installed.epoch(), Some(1));
    assert_eq!(installed.architecture, "amd64");
    assert_eq!(
        apt::parse_installed("desk-clock||amd64|install ok installed")
            .unwrap_err()
            .code,
        "not_installed"
    );

    assert_eq!(
        apt::parse_desktop_entry("[Desktop Entry]\nExec=desk-clock --gtk\n"),
        Some(vec!["desk-clock".to_owned(), "--gtk".to_owned()])
    );
}

#[test]
fn a_signed_release_stanza_binds_suite_dates_and_hashes() {
    let release = apt::parse_release(
        "Origin: Fixture\nSuite: stable\nCodename: trixie\nDate: Sat, 13 Dec 2026 00:42:00 UTC\n\
         Arch: \nArchitectures: all amd64\nComponents: main\nSHA256:\n \
         1111111111111111111111111111111111111111111111111111111111111111 1120 main/binary-amd64/Packages.gz\n",
    )
    .unwrap();
    assert_eq!(release.codename, "trixie");
    assert_eq!(release.architectures, vec!["all", "amd64"]);
    assert_eq!(release.components, vec!["main"]);
    assert_eq!(release.files["main/binary-amd64/Packages.gz"].size, 1120);
    let expired = apt::parse_release(
        "Suite: stable\nCodename: trixie\nDate: Sat, 13 Dec 2020 11:42:00 UTC\nValid-Until: Sat, 20 Dec 2020 11:42:00 UTC\n",
    )
    .unwrap_err();
    assert_eq!(expired.code, "release_expired");
    assert_eq!(
        apt::parse_release("Suite: stable\nCodename: trixie\nDate: not a date\n")
            .unwrap_err()
            .code,
        "invalid_release"
    );
}

#[test]
fn the_debian_target_is_explicit_and_pinned() {
    let definition = accepted_definition();
    let source = apt::normalize(&definition).unwrap();
    let target = apt::target(&source);
    assert_eq!(target.id, "debian:trixie:amd64");
    assert_eq!(target.family, "debian");
    assert_eq!(target.guest_arch, "amd64");
    assert_eq!(target.test_image_digest, apt::profile().verified_test_image_digest);
    assert_eq!(target.profile_digest, apt::profile_digest());
    assert_eq!(target.base_sha256, apt::profile().base_sha256);
    assert!(target.components.contains(&"main".to_owned()));
    assert!(apt::profile_trusts("B8E5F13176D2A7A75220028078DBA3BC47EF2265"));
    let guest = app::services::packages::guest::profile_by_id("debian-trixie-apt-test").unwrap();
    assert_eq!(guest.family, "debian");
    assert_eq!(guest.guest_arch, "amd64");
    assert_ne!(
        app::services::packages::guest::profile_digest_for(guest),
        app::services::packages::guest::profile_digest()
    );
    assert!(!apt::profile_trusts(&"0".repeat(40)));

    let ubuntu = apt::normalize(&ubuntu_definition()).unwrap();
    let ubuntu_target = apt::target(&ubuntu);
    assert_eq!(ubuntu_target.id, "ubuntu:noble:amd64");
    assert_eq!(ubuntu_target.family, "ubuntu");
    assert_eq!(ubuntu_target.guest_arch, "amd64");
    assert_eq!(ubuntu_target.profile, "ubuntu-noble-apt-test");
    assert!(ubuntu_target.revision().starts_with("ubuntu:noble:amd64@sha256:"));
    assert_eq!(
        ubuntu_target.test_image_digest,
        apt::profile_for("ubuntu").unwrap().verified_test_image_digest
    );
    assert_eq!(
        ubuntu_target.profile_digest,
        apt::profile_digest_for(apt::profile_for("ubuntu").unwrap())
    );
    assert_ne!(target.profile_digest, ubuntu_target.profile_digest);
    assert_ne!(target.test_image_digest, ubuntu_target.test_image_digest);
    assert_ne!(target.base_sha256, ubuntu_target.base_sha256);
    assert!(apt::profile_trusts_for(
        apt::profile_for("ubuntu").unwrap(),
        "F6ECB3762474EDA9D21B7022871920D1991BC93C"
    ));
    assert!(!apt::profile_trusts_for(
        apt::profile_for("ubuntu").unwrap(),
        "B8E5F13176D2A7A75220028078DBA3BC47EF2265"
    ));
    assert!(!apt::profile_trusts_for(
        apt::profile_for("debian").unwrap(),
        "F6ECB3762474EDA9D21B7022871920D1991BC93C"
    ));
}

#[test]
fn the_two_apt_profiles_have_separate_cache_endpoints_keys_and_suites() {
    let debian = apt::normalize(&accepted_definition()).unwrap();
    let ubuntu = apt::normalize(&ubuntu_definition()).unwrap();
    assert_ne!(debian.endpoint_key, ubuntu.endpoint_key);
    assert_ne!(debian.cache_key, ubuntu.cache_key);
    assert_ne!(debian.key_path, ubuntu.key_path);
    assert_ne!(debian.deb822, ubuntu.deb822);
    assert!(ubuntu.deb822.contains("Suites: noble"));
    assert!(
        ubuntu
            .deb822
            .contains("Signed-By: /home/ubuntu/aio/keyrings/ubuntu-archive.asc")
    );
    assert_eq!(ubuntu.profile, "ubuntu");

    // The same URL and suite cannot be relabelled from Debian to Ubuntu.
    let mut relabel = accepted_definition();
    relabel.profile = "ubuntu".to_owned();
    assert_eq!(apt::normalize(&relabel).unwrap_err().code, "wrong_suite");
    let mut wrong_key = ubuntu_definition();
    wrong_key.verification.key_id = "debian-archive".to_owned();
    assert_eq!(apt::normalize(&wrong_key).unwrap_err().code, "unsupported_verification");
    let mut wrong_suite = ubuntu_definition();
    wrong_suite.options.suite = "trixie".to_owned();
    assert_eq!(apt::normalize(&wrong_suite).unwrap_err().code, "wrong_suite");
    let mut unknown = ubuntu_definition();
    unknown.profile = "fedora".to_owned();
    assert_eq!(apt::normalize(&unknown).unwrap_err().code, "unsupported_source");
}

#[test]
fn payload_entries_and_the_entry_command_are_read_without_writing() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("desk-clock.deb");
    write_deb(&path, "desk-clock", "1.2.3-1", "amd64", "zenity");
    let payload = apt::inspect_payload(&path).unwrap();
    assert!(payload.files.contains(&"usr/bin/desk-clock".to_owned()));
    assert!(
        payload
            .files
            .contains(&"usr/share/applications/desk-clock.desktop".to_owned())
    );
    assert_eq!(
        payload.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(payload.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(payload.display_name.as_deref(), Some("Desk Clock"));
}

#[test]
fn apt_sources_accept_a_pinned_key_or_the_debian_profile_only() {
    use app::services::sources::{self, PortableOptions, SourceDefinition, VerificationInput};

    let base_options = PortableOptions {
        index_path: String::new(),
        suite: "trixie".to_owned(),
        components: vec!["main".to_owned()],
        architectures: vec!["amd64".to_owned()],
        release: String::new(),
        repo_id: String::new(),
        repodata: String::new(),
    };
    let definition = SourceDefinition {
        kind: "apt".to_owned(),
        profile: "debian".to_owned(),
        label: "Fixture".to_owned(),
        enabled: false,
        base_url: "https://fixture.example/debian/".to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "fixture".to_owned(),
            public_key: "fixture-key".to_owned(),
        },
        options: base_options.clone(),
    };
    let normalized = sources::normalize(&definition).unwrap();
    assert_eq!(normalized.kind, "apt");
    assert_eq!(normalized.profile, "debian");
    assert_eq!(normalized.trust, "signed_suite");
    assert_eq!(normalized.scheme, "pinned");
    assert_eq!(normalized.suite, "trixie");
    assert!(normalized.endpoint_key.len() == 64);
    assert!(normalized.deb822.contains("Suites: trixie"));
    assert!(normalized.deb822.contains("Signed-By:"));

    let mut official = definition.clone();
    official.verification.scheme = "profile".to_owned();
    official.verification.key_id = "debian-archive".to_owned();
    assert_eq!(sources::normalize(&official).unwrap().trust, "signed_suite");
    let mut wrong_id = official.clone();
    wrong_id.verification.key_id = "other".to_owned();
    assert_eq!(
        sources::normalize(&wrong_id).unwrap_err().code,
        "unsupported_verification"
    );

    let mut wrong_suite = definition;
    wrong_suite.options.suite = "bookworm".to_owned();
    assert_eq!(sources::normalize(&wrong_suite).unwrap_err().code, "wrong_suite");

    let ubuntu = SourceDefinition {
        kind: "apt".to_owned(),
        profile: "ubuntu".to_owned(),
        label: "Ubuntu fixture".to_owned(),
        enabled: false,
        base_url: "https://fixture.example/ubuntu/".to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "ubuntu-fixture".to_owned(),
            public_key: "ubuntu-fixture-key".to_owned(),
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: "noble".to_owned(),
            components: vec!["main".to_owned()],
            architectures: vec!["amd64".to_owned()],
            release: String::new(),
            repo_id: String::new(),
            repodata: String::new(),
        },
    };
    let normalized = sources::normalize(&ubuntu).unwrap();
    assert_eq!(normalized.profile, "ubuntu");
    assert_eq!(normalized.suite, "noble");
    assert!(normalized.deb822.contains("Suites: noble"));
    assert_ne!(normalized.endpoint_key, normalized.cache_key);
}

#[laravel::test]
async fn a_debian_package_preview_is_ready_for_the_explicit_target(_app: laravel::Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let intake_root = temp.path().join("intake");
    let path = temp.path().join("desk-clock_1.2.3-1_amd64.deb");
    write_deb(&path, "desk-clock", "1:1.2.3-1", "amd64", "zenity");
    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(&registry, &intake_root, vec![path])
        .await
        .unwrap();
    let item = &batch.items[0];
    assert_eq!(item.family, "deb");
    assert!(item.provider_available);
    assert!(item.message.contains("debian:trixie:amd64"));
    assert!(item.message.contains("ubuntu:noble:amd64"));
    assert_eq!(item.reason_code, None);

    let bad = temp.path().join("arm.deb");
    write_deb(&bad, "desk-clock", "1.2.3-1", "arm64", "");
    let batch = app::services::intake::accept_paths(&registry, &intake_root, vec![bad])
        .await
        .unwrap();
    assert_eq!(batch.items[0].family, "deb");
    assert!(!batch.items[0].provider_available);
    assert_eq!(batch.items[0].reason_code, Some("incompatible_arch"));
    Ok(())
}

#[test]
fn guest_sources_carry_the_host_certificates() {
    let scratch = tempfile::tempdir().unwrap();
    apt::prepare_scratch(scratch.path(), "Types: deb\n", "key", "ubuntu-archive").unwrap();
    let bundle = std::fs::read_to_string(scratch.path().join("ca-certificates.crt")).unwrap();
    assert!(bundle.contains("BEGIN CERTIFICATE"));
}

#[test]
fn guest_sources_never_choose_the_incomplete_sound_library() {
    let scratch = tempfile::tempdir().unwrap();
    apt::prepare_scratch(scratch.path(), "Types: deb\n", "key", "ubuntu-archive").unwrap();
    let preferences = std::fs::read_to_string(scratch.path().join("preferences")).unwrap();
    assert!(preferences.contains("Package: liboss4-salsa-asound2"));
    assert!(preferences.contains("Pin-Priority: -1"));
}
