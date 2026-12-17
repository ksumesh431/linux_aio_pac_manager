use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use app::services::packages::archive::{
    ArchiveLimits, Compression, TarMarkers, detect, extract, inspect, inspect_with, markers,
};
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::tempdir;

fn probe() -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/launch-probe")).unwrap()
}

fn png() -> Vec<u8> {
    vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0]
}

struct Item {
    path: String,
    mode: u32,
    data: Vec<u8>,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Dir,
    Symlink,
    Hardlink,
    Fifo,
}

fn item(path: &str, mode: u32, data: Vec<u8>) -> Item {
    Item {
        path: path.to_owned(),
        mode,
        data,
        kind: Kind::File,
    }
}

fn dir(path: &str) -> Item {
    Item {
        path: path.to_owned(),
        mode: 0o755,
        data: Vec::new(),
        kind: Kind::Dir,
    }
}

fn fifo(path: &str) -> Item {
    Item {
        path: path.to_owned(),
        mode: 0o644,
        data: Vec::new(),
        kind: Kind::Fifo,
    }
}

fn link(path: &str, target: &str, hard: bool) -> Item {
    Item {
        path: path.to_owned(),
        mode: 0o777,
        data: target.as_bytes().to_vec(),
        kind: if hard { Kind::Hardlink } else { Kind::Symlink },
    }
}

fn tar_bytes(items: &[Item]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for value in items {
        let mut header = tar::Header::new_gnu();
        header.set_size(value.data.len() as u64);
        header.set_mode(value.mode);
        header.set_cksum();
        match value.kind {
            Kind::File => {
                header.set_entry_type(tar::EntryType::Regular);
                builder
                    .append_data(&mut header, &value.path, value.data.as_slice())
                    .unwrap();
            }
            Kind::Dir => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_cksum();
                builder
                    .append_data(&mut header, format!("{}/", value.path), &[][..])
                    .unwrap();
            }
            Kind::Symlink => {
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header
                    .set_link_name(String::from_utf8(value.data.clone()).unwrap())
                    .unwrap();
                header.set_cksum();
                builder.append_data(&mut header, &value.path, &[][..]).unwrap();
            }
            Kind::Fifo => {
                header.set_entry_type(tar::EntryType::Fifo);
                header.set_size(0);
                header.set_cksum();
                builder.append_data(&mut header, &value.path, &[][..]).unwrap();
            }
            Kind::Hardlink => {
                header.set_entry_type(tar::EntryType::Link);
                header.set_size(0);
                header
                    .set_link_name(String::from_utf8(value.data.clone()).unwrap())
                    .unwrap();
                header.set_cksum();
                builder.append_data(&mut header, &value.path, &[][..]).unwrap();
            }
        }
    }
    builder.into_inner().unwrap()
}

fn write_compressed(path: &Path, compression: Compression, tar: &[u8]) {
    match compression {
        Compression::Tar => fs::write(path, tar).unwrap(),
        Compression::Gzip => {
            let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(tar).unwrap();
            fs::write(path, encoder.finish().unwrap()).unwrap();
        }
        Compression::Xz => {
            let mut encoder = xz2::write::XzEncoder::new(Vec::new(), 6);
            encoder.write_all(tar).unwrap();
            fs::write(path, encoder.finish().unwrap()).unwrap();
        }
        Compression::Zstd => {
            let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
            encoder.write_all(tar).unwrap();
            fs::write(path, encoder.finish().unwrap()).unwrap();
        }
        Compression::Bzip2 => {
            let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
            encoder.write_all(tar).unwrap();
            fs::write(path, encoder.finish().unwrap()).unwrap();
        }
    }
}

fn clock_tree(prefix: &str) -> Vec<Item> {
    vec![
        dir(&format!("{prefix}Clock")),
        item(&format!("{prefix}Clock/AppRun"), 0o755, probe()),
        item(&format!("{prefix}Clock/data.txt"), 0o644, b"data".to_vec()),
    ]
}

fn write_archive(path: &Path, compression: Compression, items: &[Item]) {
    write_compressed(path, compression, &tar_bytes(items));
}

#[test]
fn every_claimed_compression_round_trips_with_the_same_entry() {
    let temp = tempdir().unwrap();
    for (index, compression) in [
        Compression::Tar,
        Compression::Gzip,
        Compression::Xz,
        Compression::Zstd,
        Compression::Bzip2,
    ]
    .into_iter()
    .enumerate()
    {
        let archive_path = temp.path().join(format!("clock-{index}"));
        write_archive(&archive_path, compression, &clock_tree(""));
        assert_eq!(detect(&archive_path).unwrap(), compression);
        let preview = inspect(&archive_path).unwrap();
        assert_eq!(preview.entry.as_deref(), Some("AppRun"));
        assert_eq!(preview.metadata.name.as_deref(), None);
        assert!(preview.inventory.paths.iter().any(|entry| entry.path == "AppRun"));
        let destination = temp.path().join(format!("out-{index}"));
        extract(
            &archive_path,
            &destination,
            preview.wrapper.as_deref(),
            &preview.inventory,
            ArchiveLimits::default(),
        )
        .unwrap();
        assert_eq!(fs::read(destination.join("AppRun")).unwrap(), probe());
        assert_eq!(
            fs::metadata(destination.join("AppRun")).unwrap().permissions().mode() & 0o777,
            0o500
        );
        assert_eq!(
            fs::metadata(destination.join("data.txt")).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn one_wrapper_directory_is_stripped_and_reflected_in_the_inventory() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("wrapped.tar.gz");
    write_archive(
        &archive_path,
        Compression::Gzip,
        &[
            dir("Clock-1.2"),
            item("Clock-1.2/AppRun", 0o755, probe()),
            item("Clock-1.2/data.txt", 0o644, b"data".to_vec()),
        ],
    );
    let preview = inspect(&archive_path).unwrap();
    assert_eq!(preview.wrapper.as_deref(), Some("Clock-1.2"));
    assert_eq!(preview.entry.as_deref(), Some("AppRun"));
    assert!(
        !preview
            .inventory
            .paths
            .iter()
            .any(|entry| entry.path.starts_with("Clock-1.2"))
    );
}

#[test]
fn multiple_executable_candidates_require_a_choice() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("multi.tar");
    write_archive(
        &archive_path,
        Compression::Tar,
        &[
            item("bin/clock", 0o755, probe()),
            item("bin/helper", 0o755, probe()),
            item("data.txt", 0o644, b"data".to_vec()),
        ],
    );
    let preview = inspect(&archive_path).unwrap();
    assert_eq!(preview.entry, None);
    assert_eq!(preview.choices, vec!["bin/clock".to_owned(), "bin/helper".to_owned()]);
}

#[test]
fn special_mode_bits_are_normalized_and_never_preserved() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("setuid.tar");
    write_archive(
        &archive_path,
        Compression::Tar,
        &[
            item("AppRun", 0o6755, probe()),
            item("data.txt", 0o4644, b"data".to_vec()),
        ],
    );
    let preview = inspect(&archive_path).unwrap();
    assert_eq!(preview.entry.as_deref(), Some("AppRun"));
    assert!(preview.inventory.paths.iter().all(|entry| entry.mode & 0o7000 == 0));
    let destination = temp.path().join("setuid-out");
    extract(
        &archive_path,
        &destination,
        preview.wrapper.as_deref(),
        &preview.inventory,
        ArchiveLimits::default(),
    )
    .unwrap();
    assert_eq!(
        fs::metadata(destination.join("AppRun")).unwrap().permissions().mode() & 0o7777,
        0o500
    );
    assert_eq!(
        fs::metadata(destination.join("data.txt")).unwrap().permissions().mode() & 0o7777,
        0o600
    );
}

#[test]
fn electron_helpers_and_shared_libraries_are_not_entrypoint_choices() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("code-stable-x64-1.0.tar.gz");
    write_archive(
        &archive_path,
        Compression::Gzip,
        &[
            dir("VSCode-linux-x64"),
            item("VSCode-linux-x64/code", 0o755, probe()),
            item("VSCode-linux-x64/chrome-sandbox", 0o4755, probe()),
            item("VSCode-linux-x64/chrome_crashpad_handler", 0o755, probe()),
            item("VSCode-linux-x64/libffmpeg.so", 0o755, probe()),
            item("VSCode-linux-x64/libvk.so.1", 0o755, probe()),
            item("VSCode-linux-x64/updater_bootstrap", 0o755, probe()),
        ],
    );
    let preview = inspect(&archive_path).unwrap();
    assert_eq!(preview.wrapper.as_deref(), Some("VSCode-linux-x64"));
    assert_eq!(preview.entry.as_deref(), Some("code"));
    assert!(preview.choices.is_empty());
}

#[test]
fn desktop_exec_selects_a_contained_binary_and_metadata() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("desktop.tar");
    write_archive(
        &archive_path,
        Compression::Tar,
        &[
            item("bin/clock", 0o755, probe()),
            item("bin/other", 0o755, probe()),
            item(
                "clock.desktop",
                0o644,
                b"[Desktop Entry]\nName=Clock\nExec=bin/clock\nIcon=clock\nX-AppImage-Version=1.2.3\n".to_vec(),
            ),
            item("clock.png", 0o644, png()),
        ],
    );
    let preview = inspect(&archive_path).unwrap();
    assert_eq!(preview.entry.as_deref(), Some("bin/clock"));
    assert_eq!(preview.metadata.name.as_deref(), Some("Clock"));
    assert_eq!(preview.metadata.version.as_deref(), Some("1.2.3"));
    assert!(preview.metadata.icon.is_some());
}

#[test]
fn unsafe_archives_are_rejected_before_extraction() {
    let temp = tempdir().unwrap();
    let cases: Vec<(&str, Vec<Item>)> = vec![
        (
            "symlink",
            vec![item("AppRun", 0o755, probe()), link("escape", "../outside", false)],
        ),
        (
            "hardlink",
            vec![item("AppRun", 0o755, probe()), link("escape", "AppRun", true)],
        ),
        (
            "duplicate",
            vec![item("AppRun", 0o755, probe()), item("./AppRun", 0o755, probe())],
        ),
        (
            "collision",
            vec![
                item("AppRun", 0o755, probe()),
                item("AppRun/child", 0o644, b"x".to_vec()),
            ],
        ),
        ("fifo", vec![item("AppRun", 0o755, probe()), fifo("pipe")]),
    ];
    for (name, items) in cases {
        let archive_path = temp.path().join(format!("{name}.tar"));
        write_archive(&archive_path, Compression::Tar, &items);
        assert!(inspect(&archive_path).is_err(), "{name} should be rejected");
    }
    for (name, path) in [
        ("traversal", "../outside"),
        ("nested", "safe/../../outside"),
        ("absolute", "/outside"),
    ] {
        let archive_path = temp.path().join(format!("{name}.tar"));
        fs::write(&archive_path, raw_path_tar(path)).unwrap();
        assert_no_escape(&archive_path, name);
        fs::write(&archive_path, pax_path_tar(path)).unwrap();
        assert_no_escape(&archive_path, name);
    }

    let archive_path = temp.path().join("truncated.tar");
    let mut bytes = tar_bytes(&clock_tree(""));
    bytes.truncate(bytes.len() / 2);
    fs::write(&archive_path, bytes).unwrap();
    assert!(inspect(&archive_path).is_err(), "truncated stream should fail");
}

fn assert_no_escape(archive_path: &Path, name: &str) {
    if let Ok(preview) = inspect(archive_path) {
        for entry in &preview.entries {
            assert!(
                !entry.path.starts_with('/') && entry.path.split('/').all(|part| part != ".." && part != "."),
                "{name} escaped as {:?}",
                entry.path
            );
        }
    } else {
        // Rejection is the preferred outcome.
    }
}

fn pax_path_tar(path: &str) -> Vec<u8> {
    let mut record = format!(" path={path}\n").into_bytes();
    let mut length = record.len() + 1;
    loop {
        let candidate = format!("{length}{}", String::from_utf8_lossy(&record));
        if candidate.len() == length {
            record = candidate.into_bytes();
            break;
        }
        length = candidate.len();
    }
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::XHeader);
    header.set_size(record.len() as u64);
    header.set_mode(0o644);
    header.set_path("PaxHeaders/0").unwrap();
    header.set_cksum();
    let mut bytes = header.as_bytes().to_vec();
    bytes.extend_from_slice(&record);
    let padding = (512 - record.len() % 512) % 512;
    bytes.extend(std::iter::repeat_n(0, padding));
    bytes.extend_from_slice(&tar_bytes(&[item("placeholder", 0o644, b"x".to_vec())]));
    bytes
}

fn raw_path_tar(path: &str) -> Vec<u8> {
    let mut bytes = tar_bytes(&[item("placeholder", 0o644, b"x".to_vec())]);
    bytes[..100].fill(0);
    bytes[..path.len()].copy_from_slice(path.as_bytes());
    bytes[148..156].fill(b' ');
    let sum: u32 = bytes[..512].iter().map(|byte| u32::from(*byte)).sum();
    let checksum = format!("{sum:06o}\0 ");
    bytes[148..156].copy_from_slice(checksum.as_bytes());
    bytes
}

#[test]
fn long_names_are_normalized_and_round_trip() {
    let temp = tempdir().unwrap();
    let long = format!("Clock/{}/data.txt", "a".repeat(120));
    let archive_path = temp.path().join("long.tar.gz");
    write_archive(
        &archive_path,
        Compression::Gzip,
        &[item("AppRun", 0o755, probe()), item(&long, 0o644, b"long".to_vec())],
    );
    let preview = inspect(&archive_path).unwrap();
    assert!(preview.inventory.paths.iter().any(|entry| entry.path == long));
    let destination = temp.path().join("long-out");
    extract(
        &archive_path,
        &destination,
        preview.wrapper.as_deref(),
        &preview.inventory,
        ArchiveLimits::default(),
    )
    .unwrap();
    assert_eq!(fs::read(destination.join(long)).unwrap(), b"long");
}

#[test]
fn no_entrypoint_is_reported_for_data_scripts_and_invalid_elf() {
    let temp = tempdir().unwrap();
    for (name, items) in [
        ("data", vec![item("data.txt", 0o644, b"data".to_vec())]),
        ("script", vec![item("AppRun", 0o755, b"#!/bin/sh\nexit 0\n".to_vec())]),
        (
            "badelf",
            vec![item("AppRun", 0o755, vec![0x7f, b'E', b'L', b'F', 1, 1, 0, 0])],
        ),
    ] {
        let archive_path = temp.path().join(format!("{name}.tar"));
        write_archive(&archive_path, Compression::Tar, &items);
        let preview = inspect(&archive_path).unwrap();
        assert_eq!(preview.entry, None, "{name}");
        assert!(preview.choices.is_empty(), "{name}");
    }
}

#[test]
fn changed_bytes_and_expansion_limits_fail_extraction() {
    let temp = tempdir().unwrap();
    let archive_path = temp.path().join("changed.tar");
    write_archive(&archive_path, Compression::Tar, &clock_tree(""));
    let preview = inspect(&archive_path).unwrap();

    let mut bytes = fs::read(&archive_path).unwrap();
    let position = bytes.windows(4).position(|window| window == b"data").unwrap();
    bytes[position] = b'D';
    fs::write(&archive_path, bytes).unwrap();
    let result = extract(
        &archive_path,
        &temp.path().join("changed-out"),
        preview.wrapper.as_deref(),
        &preview.inventory,
        ArchiveLimits::default(),
    );
    assert!(result.is_err());

    let small = ArchiveLimits {
        max_expanded: 4,
        ..ArchiveLimits::default()
    };
    let archive_path = temp.path().join("limit.tar");
    write_archive(&archive_path, Compression::Tar, &clock_tree(""));
    assert!(inspect_with(&archive_path, small).is_err());
}

#[test]
fn packaging_markers_are_detected_before_generic_tar() {
    let temp = tempdir().unwrap();
    for (name, items, expected) in [
        (
            "pacman",
            vec![item(".PKGINFO", 0o644, b"marker".to_vec())],
            TarMarkers::Pacman,
        ),
        (
            "aur",
            vec![item(".SRCINFO", 0o644, b"marker".to_vec())],
            TarMarkers::Aur,
        ),
        (
            "xbps",
            vec![
                item("files.plist", 0o644, b"files".to_vec()),
                item("props.plist", 0o644, b"props".to_vec()),
            ],
            TarMarkers::Xbps,
        ),
        (
            "desk-clock-1.2-x86_64-2",
            vec![
                item("install/slack-desc", 0o644, b"desk-clock: desc\n".to_vec()),
                item("usr/bin/clock", 0o755, probe()),
            ],
            TarMarkers::Slackware,
        ),
        (
            "ambiguous",
            vec![
                item(".PKGINFO", 0o644, b"pkg".to_vec()),
                item("install/slack-desc", 0o644, b"desk-clock: desc\n".to_vec()),
                item("usr/bin/clock", 0o755, probe()),
            ],
            TarMarkers::Incomplete,
        ),
        (
            "generic",
            vec![item("data.txt", 0o644, b"data".to_vec())],
            TarMarkers::Generic,
        ),
    ] {
        let archive_path = temp.path().join(format!("{name}.tar.gz"));
        write_archive(&archive_path, Compression::Gzip, &items);
        assert_eq!(
            markers(&archive_path, &archive_path.file_name().unwrap().to_string_lossy()).unwrap(),
            expected,
            "{name}"
        );
    }
}

#[laravel::test]
async fn tgz_and_txz_aliases_stay_portable_but_guest_packages_do_not(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let root = temp.path().join("data");
    let portable_tgz = temp.path().join("portable.tgz");
    write_archive(&portable_tgz, Compression::Gzip, &clock_tree(""));
    let portable_txz = temp.path().join("portable.txz");
    write_archive(&portable_txz, Compression::Xz, &clock_tree(""));
    let xbps = temp.path().join("clock.xbps");
    write_archive(
        &xbps,
        Compression::Xz,
        &[
            item("files.plist", 0o644, b"files".to_vec()),
            item("props.plist", 0o644, b"props".to_vec()),
            item("AppRun", 0o755, probe()),
        ],
    );
    let slackware = temp.path().join("desk-clock-1.2-x86_64-2.txz");
    write_archive(
        &slackware,
        Compression::Xz,
        &[
            item("install/slack-desc", 0o644, b"desk-clock: desc\n".to_vec()),
            item("usr/bin/clock", 0o755, probe()),
            item("AppRun", 0o755, probe()),
        ],
    );
    let ambiguous = temp.path().join("mixed.tar.gz");
    write_archive(
        &ambiguous,
        Compression::Gzip,
        &[
            item(".PKGINFO", 0o644, b"pkg".to_vec()),
            item("install/slack-desc", 0o644, b"desc".to_vec()),
            item("AppRun", 0o755, probe()),
        ],
    );

    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(
        &registry,
        &root,
        vec![portable_tgz, portable_txz, xbps, slackware, ambiguous],
    )
    .await
    .unwrap();
    assert_eq!(batch.items[0].family, "tar");
    assert!(batch.items[0].provider_available);
    assert_eq!(batch.items[1].family, "tar");
    assert!(batch.items[1].provider_available);
    assert_eq!(batch.items[2].family, "xbps");
    assert!(!batch.items[2].provider_available);
    assert_eq!(batch.items[3].family, "slackware");
    assert!(!batch.items[3].provider_available);
    assert_eq!(batch.items[4].family, "ambiguous");
    assert!(!batch.items[4].provider_available);
    Ok(())
}

#[laravel::test]
async fn intake_keeps_foreign_package_archives_out_of_generic_tar(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let root = temp.path().join("data");
    let pacman = temp.path().join("clock.pkg.tar.zst");
    write_archive(
        &pacman,
        Compression::Zstd,
        &[item(".PKGINFO", 0o644, b"pkgname = clock\n".to_vec())],
    );
    let aur = temp.path().join("clock.tar.gz");
    write_archive(
        &aur,
        Compression::Gzip,
        &[item("PKGBUILD", 0o644, b"pkgname=clock\n".to_vec())],
    );
    let apk = temp.path().join("clock.apk");
    write_archive(&apk, Compression::Gzip, &[item("data.txt", 0o644, b"x".to_vec())]);

    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(&registry, &root, vec![pacman, aur, apk])
        .await
        .unwrap();
    assert_eq!(batch.items[0].family, "pacman");
    assert_eq!(batch.items[1].family, "aur");
    assert_eq!(batch.items[2].family, "apk");
    assert!(batch.items.iter().all(|item| !item.provider_available));
    Ok(())
}

#[laravel::test]
async fn f09_package_archives_route_as_documented(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let root = temp.path().join("data");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f09");
    let names = [
        "portable.tgz",
        "portable.txz",
        "desk-clock-1.2-x86_64-2.txz",
        "clock.xbps",
        "mixed.tar.gz",
        "half-plist.tgz",
        "late-marker.tgz",
        "wrong-codec.tgz",
        "truncated.tgz",
    ];
    let registry = app::services::intake::IntakeRegistry::default();
    let mut items = Vec::new();
    for chunk in [&names[..8], &names[8..]] {
        let batch = app::services::intake::accept_paths(
            &registry,
            &root,
            chunk.iter().map(|name| fixtures.join(name)).collect(),
        )
        .await
        .unwrap();
        items.extend(batch.items);
    }
    let expected = [
        ("tar", true, None),
        ("tar", true, None),
        ("slackware", false, Some("no_entrypoint")),
        ("xbps", false, Some("invalid_package")),
        ("ambiguous", false, Some("ambiguous_archive")),
        ("ambiguous", false, Some("ambiguous_archive")),
        ("pacman", false, Some("invalid_version")),
        ("format_mismatch", false, Some("format_mismatch")),
        ("unreadable", false, Some("unreadable")),
    ];
    assert_eq!(items.len(), expected.len());
    for (item, (family, available, reason)) in items.iter().zip(expected) {
        assert_eq!(item.family, family, "{}", item.safe_name);
        assert_eq!(item.provider_available, available, "{}", item.safe_name);
        assert_eq!(item.reason_code, reason, "{}", item.safe_name);
    }
    Ok(())
}
