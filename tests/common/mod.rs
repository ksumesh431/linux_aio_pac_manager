#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub fn probe_bytes() -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/launch-probe")).unwrap()
}

/// Type 2 fixture: the launch probe plus a minimal, bounded SquashFS superblock.
pub fn appimage_type2(path: &Path) -> PathBuf {
    let mut bytes = probe_bytes();
    bytes[8] = 0x41;
    bytes[9] = 0x49;
    bytes[10] = 0x02;
    let offset = 16_384_u64;
    bytes[0x28..0x30].copy_from_slice(&offset.to_le_bytes());
    bytes[0x3a..0x3c].copy_from_slice(&0_u16.to_le_bytes());
    bytes[0x3c..0x3e].copy_from_slice(&0_u16.to_le_bytes());
    bytes.resize(offset as usize + 4096, 0);
    let superblock = &mut bytes[offset as usize..offset as usize + 96];
    superblock[0..4].copy_from_slice(b"hsqs");
    superblock[4..8].copy_from_slice(&1_u32.to_le_bytes());
    superblock[12..16].copy_from_slice(&4096_u32.to_le_bytes());
    superblock[28..30].copy_from_slice(&4_u16.to_le_bytes());
    superblock[30..32].copy_from_slice(&0_u16.to_le_bytes());
    superblock[32..40].copy_from_slice(&1_u64.to_le_bytes());
    superblock[40..48].copy_from_slice(&4096_u64.to_le_bytes());
    fs::write(path, &bytes).unwrap();
    path.to_path_buf()
}

/// Type 1 fixture: the launch probe plus a minimal ISO 9660 volume with desktop metadata.
pub fn appimage_type1(path: &Path, with_metadata: bool) -> PathBuf {
    let mut bytes = probe_bytes();
    bytes[8] = 0x41;
    bytes[9] = 0x49;
    bytes[10] = 0x01;
    bytes.resize(0x8000, 0);

    let desktop = b"[Desktop Entry]\nName=Clock Probe\nComment=Fixture\nX-AppImage-ID=org.example.ClockProbe\nX-AppImage-Version=1.2.3\nIcon=clock\nExec=/should/never/run\n";
    let icon = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    let root_lba = 20_u32;
    let desktop_lba = 21_u32;
    let icon_lba = 22_u32;
    let total = 23 * 2048;
    bytes.resize(total, 0);

    let pvd = &mut bytes[0x8000..0x8800];
    pvd[0] = 1;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 1;
    pvd[128..130].copy_from_slice(&2048_u16.to_le_bytes());
    write_record(&mut pvd[156..], root_lba, 2048, true, &[0]);

    let directory = &mut bytes[root_lba as usize * 2048..(root_lba as usize + 1) * 2048];
    let mut position = 0;
    if with_metadata {
        position += write_record(
            &mut directory[position..],
            desktop_lba,
            desktop.len() as u32,
            false,
            b"CLOCK.DESKTOP;1",
        );
        position += write_record(
            &mut directory[position..],
            icon_lba,
            icon.len() as u32,
            false,
            b"clock.png",
        );
    }
    directory[position] = 0;

    if with_metadata {
        let desktop_offset = desktop_lba as usize * 2048;
        bytes[desktop_offset..desktop_offset + desktop.len()].copy_from_slice(desktop);
        let icon_offset = icon_lba as usize * 2048;
        bytes[icon_offset..icon_offset + icon.len()].copy_from_slice(&icon);
    }

    fs::write(path, &bytes).unwrap();
    path.to_path_buf()
}

pub fn ordinary_elf(path: &Path) -> PathBuf {
    fs::write(path, probe_bytes()).unwrap();
    path.to_path_buf()
}

pub fn invalid_layout(path: &Path) -> PathBuf {
    let mut bytes = probe_bytes();
    bytes[8] = 0x41;
    bytes[9] = 0x49;
    bytes[10] = 0x02;
    bytes[0x28..0x30].copy_from_slice(&u64::MAX.to_le_bytes());
    fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

pub fn wrong_architecture(path: &Path) -> PathBuf {
    appimage_type2(path);
    let mut bytes = fs::read(path).unwrap();
    bytes[18..20].copy_from_slice(&183_u16.to_le_bytes());
    fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

fn write_record(target: &mut [u8], extent: u32, size: u32, directory: bool, name: &[u8]) -> usize {
    let length = 33 + name.len() + usize::from(name.len().is_multiple_of(2));
    let record = &mut target[..length];
    record.fill(0);
    record[0] = length as u8;
    record[2..6].copy_from_slice(&extent.to_le_bytes());
    record[10..14].copy_from_slice(&size.to_le_bytes());
    record[25] = if directory { 0x02 } else { 0 };
    record[32] = name.len() as u8;
    record[33..33 + name.len()].copy_from_slice(name);
    length
}

use app::services::packages::archive::Compression;

pub fn tar_clock(path: &Path, compression: Compression, wrapper: Option<&str>) -> PathBuf {
    let prefix = wrapper.map(|wrapper| format!("{wrapper}/")).unwrap_or_default();
    let desktop = b"[Desktop Entry]\nName=Clock Tar\nExec=AppRun\nIcon=clock\nX-AppImage-Version=2.0.0\n";
    let icon = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    let tar = tar_with(&[
        (format!("{prefix}AppRun"), 0o755, probe_bytes(), false),
        (format!("{prefix}data.txt"), 0o644, b"data".to_vec(), false),
        (format!("{prefix}clock.desktop"), 0o644, desktop.to_vec(), false),
        (format!("{prefix}clock.png"), 0o644, icon.to_vec(), false),
    ]);
    write_archive(path, compression, &tar);
    path.to_path_buf()
}

pub fn tar_data(path: &Path) -> PathBuf {
    let tar = tar_with(&[("data.txt".to_owned(), 0o644, b"data".to_vec(), false)]);
    write_archive(path, Compression::Tar, &tar);
    path.to_path_buf()
}

pub fn tar_multi(path: &Path, compression: Compression) -> PathBuf {
    let tar = tar_with(&[
        ("bin/clock".to_owned(), 0o755, probe_bytes(), false),
        ("bin/helper".to_owned(), 0o755, probe_bytes(), false),
    ]);
    write_archive(path, compression, &tar);
    path.to_path_buf()
}

fn tar_with(items: &[(String, u32, Vec<u8>, bool)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, mode, data, directory) in items {
        let mut header = tar::Header::new_gnu();
        header.set_size(if *directory { 0 } else { data.len() as u64 });
        header.set_mode(*mode);
        header.set_cksum();
        if *directory {
            header.set_entry_type(tar::EntryType::Directory);
            builder.append_data(&mut header, format!("{path}/"), &[][..]).unwrap();
        } else {
            builder.append_data(&mut header, path, data.as_slice()).unwrap();
        }
    }
    builder.into_inner().unwrap()
}

fn write_archive(path: &Path, compression: Compression, tar: &[u8]) {
    use std::io::Write;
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

pub fn real_tar_archive(path: &Path, compression: Compression, app_dir: &Path) -> PathBuf {
    let mut items = vec![];
    for entry in fs::read_dir(app_dir).unwrap().filter_map(Result::ok) {
        let metadata = entry.metadata().unwrap();
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let mode = if metadata.permissions().mode() & 0o111 != 0 {
            0o755
        } else {
            0o644
        };
        let data = fs::read(entry.path()).unwrap();
        items.push((format!("ClockProbe-2.0/{name}"), mode, data, false));
    }
    let tar = tar_with(&items);
    write_archive(path, compression, &tar);
    path.to_path_buf()
}
