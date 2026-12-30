//! Read-only AppImage inspection. Nothing here executes or mounts the image.
//!
//! Type 2 layout is the ELF runtime followed by a SquashFS image located by
//! `e_shoff`. Type 1 layout is the ELF runtime followed by an ISO 9660 image.
//! Optional desktop metadata is read from the ISO 9660 tree; Type 2 images use
//! the safe filename fallback until a reviewed SquashFS reader is added.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;

pub const FUSE_DEVICE: &str = "/dev/fuse";
const ELF_HEADER: usize = 64;
const ISO_PVD_OFFSET: u64 = 16 * 2048;
const ISO_SECTOR: u64 = 2048;
const MAX_DESKTOP: usize = 64 * 1024;
const MAX_ICON: usize = 512 * 1024;
const MAX_DIRECTORY: u64 = 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Type1,
    Type2,
}

impl ImageKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Type1 => "type1",
            Self::Type2 => "type2",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopMetadata {
    pub name: Option<String>,
    pub native_id: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AppImageInfo {
    pub kind: ImageKind,
    pub arch: String,
    pub size: u64,
    pub metadata: DesktopMetadata,
    pub metadata_source: &'static str,
    pub icon: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImageError {
    pub code: &'static str,
    pub message: String,
}

impl AppImageError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Inspect a staged AppImage without executing it.
pub fn inspect(path: &Path) -> Result<AppImageInfo, AppImageError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppImageError::new("unreadable", format!("cannot read the file: {error}")))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(AppImageError::new("not_a_file", "only a regular file can be inspected"));
    }
    let size = metadata.len();
    if size < ELF_HEADER as u64 {
        return Err(AppImageError::new(
            "not_appimage",
            "the file is too small to be an AppImage",
        ));
    }

    let mut file =
        File::open(path).map_err(|error| AppImageError::new("unreadable", format!("cannot open the file: {error}")))?;
    let header = read_at(&mut file, 0, ELF_HEADER)?;
    let elf = Elf::parse(&header, size)?;

    let marker = header
        .get(8..11)
        .ok_or_else(|| AppImageError::new("not_appimage", "the file has no AppImage marker"))?;
    if header[0..4] != [0x7f, b'E', b'L', b'F'] || marker[0..2] != [0x41, 0x49] {
        return Err(AppImageError::new(
            "not_appimage",
            "the file is not an AppImage runtime",
        ));
    }
    let kind = match marker[2] {
        1 => ImageKind::Type1,
        2 => ImageKind::Type2,
        _ => {
            return Err(AppImageError::new(
                "unsupported_appimage_version",
                "only AppImage type 1 and type 2 runtimes are recognized",
            ));
        }
    };

    match kind {
        ImageKind::Type2 => verify_type2(&mut file, size, &elf)?,
        ImageKind::Type1 => verify_type1(&mut file, size)?,
    }

    let arch = elf.arch()?;
    let host = host_arch();
    if arch != host {
        return Err(AppImageError::new(
            "wrong_architecture",
            format!("this image targets {arch}, but this machine is {host}"),
        ));
    }

    let (metadata, metadata_source, icon) = match kind {
        ImageKind::Type1 => match iso_metadata(&mut file, size) {
            Ok(Some((metadata, icon))) => (metadata, "desktop", icon),
            Ok(None) | Err(_) => (DesktopMetadata::default(), "fallback", None),
        },
        ImageKind::Type2 => (DesktopMetadata::default(), "fallback", None),
    };

    Ok(AppImageInfo {
        kind,
        arch,
        size,
        metadata,
        metadata_source,
        icon,
    })
}

/// FUSE is required to mount an AppImage at launch time. A missing device is an
/// explicit provider limitation, never a reason to extract and run other code.
#[must_use]
pub fn fuse_available(device: &Path) -> bool {
    device.exists()
        && OpenOptions::new()
            .read(true)
            .write(true)
            .open(device)
            .is_ok_and(|file| {
                file.metadata()
                    .is_ok_and(|metadata| metadata.file_type().is_char_device())
            })
}

/// Older AppImage runtimes load `libfuse.so.2` themselves and stop at once without it.
#[must_use]
pub fn lacks_fuse2(payload: &Path, library_dirs: &[&Path]) -> bool {
    use std::io::Read as _;
    const LIBRARY: &[u8] = b"libfuse.so.2";
    if library_dirs
        .iter()
        .any(|directory| directory.join("libfuse.so.2").exists())
    {
        return false;
    }
    let mut runtime = Vec::new();
    std::fs::File::open(payload).is_ok_and(|file| file.take(2 * 1024 * 1024).read_to_end(&mut runtime).is_ok())
        && runtime.windows(LIBRARY.len()).any(|window| window == LIBRARY)
}

/// Check the mount options that contain `path` for `noexec` without touching the mount.
#[must_use]
pub fn exec_allowed(mountinfo: &str, path: &Path) -> bool {
    let path = path.to_string_lossy();
    let mut best: Option<(usize, bool)> = None;
    for line in mountinfo.lines() {
        let Some(fields) = line.split_once(" - ").map(|(left, _)| left) else {
            continue;
        };
        let mut parts = fields.split(' ');
        let _id = parts.next();
        let _parent = parts.next();
        let _device = parts.next();
        let _root = parts.next();
        let Some(mount_point) = parts.next() else {
            continue;
        };
        let mount_point = decode_mount_escape(mount_point);
        let inside = mount_point == "/" || path == mount_point || path.starts_with(&format!("{mount_point}/"));
        if !inside {
            continue;
        }
        let Some(options) = parts.next() else {
            continue;
        };
        let noexec = options.split(',').any(|option| option == "noexec");
        if best.is_none_or(|(length, _)| mount_point.len() >= length) {
            best = Some((mount_point.len(), noexec));
        }
    }
    best.is_some_and(|(_, noexec)| !noexec)
}

/// Read the live mount table and answer whether executables can run under `path`.
#[must_use]
pub fn filesystem_allows_exec(path: &Path) -> bool {
    std::fs::read_to_string("/proc/self/mountinfo").is_ok_and(|table| exec_allowed(&table, path))
}

fn decode_mount_escape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && index + 3 < bytes.len()
            && let Ok(octal) = u8::from_str_radix(&value[index + 1..index + 4], 8)
        {
            decoded.push(octal);
            index += 4;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

struct Elf {
    class: u8,
    shoff: u64,
    shentsize: u16,
    shnum: u16,
    machine: u16,
}

impl Elf {
    fn parse(header: &[u8], size: u64) -> Result<Self, AppImageError> {
        if header.len() < ELF_HEADER {
            return Err(AppImageError::new("not_appimage", "the ELF header is incomplete"));
        }
        let class = header[4];
        let data = header[5];
        if !matches!(class, 1 | 2) || data != 1 {
            return Err(AppImageError::new(
                "not_appimage",
                "the file is not a little-endian ELF executable",
            ));
        }
        let machine = u16::from_le_bytes([header[18], header[19]]);
        let (shoff, shentsize, shnum) = if class == 2 {
            (
                u64::from_le_bytes(header[0x28..0x30].try_into().expect("eight bytes")),
                u16::from_le_bytes([header[0x3a], header[0x3b]]),
                u16::from_le_bytes([header[0x3c], header[0x3d]]),
            )
        } else {
            (
                u64::from(u32::from_le_bytes(header[0x20..0x24].try_into().expect("four bytes"))),
                u16::from_le_bytes([header[0x2e], header[0x2f]]),
                u16::from_le_bytes([header[0x30], header[0x31]]),
            )
        };
        if shoff > size {
            return Err(AppImageError::new(
                "invalid_layout",
                "the ELF section table is out of bounds",
            ));
        }
        Ok(Self {
            class,
            shoff,
            shentsize,
            shnum,
            machine,
        })
    }

    fn arch(&self) -> Result<String, AppImageError> {
        if self.class == 1 && self.machine != 3 {
            return Err(AppImageError::new(
                "unsupported_arch",
                "this 32-bit image is not an i686 build",
            ));
        }
        match self.machine {
            62 => Ok("x86_64".to_owned()),
            3 => Ok("i686".to_owned()),
            183 => Ok("aarch64".to_owned()),
            40 => Ok("armhf".to_owned()),
            other => Err(AppImageError::new(
                "unsupported_arch",
                format!("this image targets an unsupported CPU (ELF machine {other})"),
            )),
        }
    }
}

fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        "arm" => "armhf",
        other => other,
    }
}

fn verify_type2(file: &mut File, size: u64, elf: &Elf) -> Result<(), AppImageError> {
    if elf.shoff == 0 || elf.shoff + 4 > size {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 2 image has no bounded SquashFS offset",
        ));
    }
    // Legacy appimagetool leaves an empty section table at e_shoff; newer runtimes
    // keep their normal section headers and place SquashFS immediately after them.
    let table_end = elf
        .shoff
        .checked_add(u64::from(elf.shnum) * u64::from(elf.shentsize))
        .filter(|offset| *offset + 4 <= size);
    let offset = if read_at(file, elf.shoff, 4)? == b"hsqs" {
        elf.shoff
    } else if let Some(offset) = table_end
        && read_at(file, offset, 4)? == b"hsqs"
    {
        offset
    } else {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 2 image does not contain a SquashFS image at its declared offset",
        ));
    };
    let superblock = read_at(file, offset, 96)?;
    let inodes = u32::from_le_bytes(superblock[4..8].try_into().expect("four bytes"));
    let block_size = u32::from_le_bytes(superblock[12..16].try_into().expect("four bytes"));
    let major = u16::from_le_bytes([superblock[28], superblock[29]]);
    let minor = u16::from_le_bytes([superblock[30], superblock[31]]);
    let root_inode = u64::from_le_bytes(superblock[32..40].try_into().expect("eight bytes"));
    let bytes_used = u64::from_le_bytes(superblock[40..48].try_into().expect("eight bytes"));
    if major != 4
        || minor != 0
        || inodes == 0
        || root_inode == 0
        || !block_size.is_power_of_two()
        || !(4096..=1024 * 1024).contains(&block_size)
        || bytes_used == 0
        || bytes_used > size - offset
    {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 2 image has an invalid or truncated SquashFS superblock",
        ));
    }
    if elf.shnum > 0
        && elf.shentsize > 0
        && elf
            .shoff
            .checked_add(u64::from(elf.shnum) * u64::from(elf.shentsize))
            .is_none_or(|end| end > size)
    {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 2 section table extends past the end of the file",
        ));
    }
    Ok(())
}

fn verify_type1(file: &mut File, size: u64) -> Result<(), AppImageError> {
    if size < ISO_PVD_OFFSET + ISO_SECTOR {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 1 image is too small for its ISO 9660 volume",
        ));
    }
    let pvd = read_at(file, ISO_PVD_OFFSET, 7)?;
    if pvd[1..6] != *b"CD001" {
        return Err(AppImageError::new(
            "invalid_layout",
            "the type 1 image does not contain an ISO 9660 volume descriptor",
        ));
    }
    Ok(())
}

type IsoMetadata = (DesktopMetadata, Option<Vec<u8>>);

fn iso_metadata(file: &mut File, size: u64) -> Result<Option<IsoMetadata>, AppImageError> {
    if size < ISO_PVD_OFFSET + ISO_SECTOR {
        return Ok(None);
    }
    let pvd = read_at(file, ISO_PVD_OFFSET, ISO_SECTOR as usize)?;
    if pvd[0] != 1 || pvd[1..6] != *b"CD001" {
        return Ok(None);
    }
    let block_size = u64::from(u16::from_le_bytes([pvd[128], pvd[129]]));
    let block_size = if (512..=4096).contains(&block_size) {
        block_size
    } else {
        ISO_SECTOR
    };
    let record = pvd
        .get(156..156 + 34)
        .ok_or_else(|| AppImageError::new("invalid_layout", "the ISO root directory is missing"))?;
    let root_extent = u64::from(u32::from_le_bytes(record[2..6].try_into().expect("four bytes")));
    let root_size = u64::from(u32::from_le_bytes(record[10..14].try_into().expect("four bytes")));
    if root_size == 0 || root_size > MAX_DIRECTORY {
        return Ok(None);
    }
    let root_offset = root_extent
        .checked_mul(block_size)
        .ok_or_else(|| AppImageError::new("invalid_layout", "the ISO root directory offset overflows"))?;
    let directory = read_at(file, root_offset, root_size as usize)?;

    let mut desktop_entry = None;
    let mut dir_icon = None;
    for entry in IsoEntries::new(&directory) {
        let lower = entry.name.to_ascii_lowercase();
        if lower.ends_with(".desktop") && desktop_entry.is_none() {
            desktop_entry = Some(entry);
        } else if lower == ".diricon" {
            dir_icon = Some(entry);
        }
    }

    let Some(entry) = desktop_entry else {
        return Ok(None);
    };
    let desktop = read_iso_file(file, &entry, block_size, MAX_DESKTOP)?;
    let metadata = parse_desktop(&desktop);

    let icon_entry = dir_icon.or_else(|| {
        let wanted = metadata_icon(&desktop)?;
        let wanted = format!("{wanted}.png").to_ascii_lowercase();
        IsoEntries::new(&directory)
            .into_iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(&wanted))
    });
    let icon = icon_entry
        .and_then(|entry| read_iso_file(file, &entry, block_size, MAX_ICON).ok())
        .filter(|bytes| bytes.starts_with(&PNG_SIGNATURE));

    Ok(Some((metadata, icon)))
}

fn read_iso_file(file: &mut File, entry: &IsoEntry, block_size: u64, limit: usize) -> Result<Vec<u8>, AppImageError> {
    if entry.size == 0 || entry.size > limit as u64 {
        return Err(AppImageError::new(
            "invalid_layout",
            "an ISO file is larger than the metadata limit",
        ));
    }
    let offset = entry
        .extent
        .checked_mul(block_size)
        .ok_or_else(|| AppImageError::new("invalid_layout", "the ISO file offset overflows"))?;
    read_at(file, offset, entry.size as usize)
}

struct IsoEntry {
    extent: u64,
    size: u64,
    name: String,
}

struct IsoEntries<'a> {
    directory: &'a [u8],
    position: usize,
}

impl<'a> IsoEntries<'a> {
    fn new(directory: &'a [u8]) -> Self {
        Self { directory, position: 0 }
    }
}

impl Iterator for IsoEntries<'_> {
    type Item = IsoEntry;

    fn next(&mut self) -> Option<Self::Item> {
        while self.position < self.directory.len() {
            let length = usize::from(self.directory[self.position]);
            if length == 0 {
                // Jump to the next logical sector.
                self.position = (self.position / ISO_SECTOR as usize + 1) * ISO_SECTOR as usize;
                continue;
            }
            let record = self.directory.get(self.position..self.position + length);
            self.position += length;
            let record = record?;
            if record.len() < 34 || record[25] & 0x02 != 0 {
                continue;
            }
            let name_length = usize::from(record[32]);
            let name = record.get(33..33 + name_length)?;
            let name = String::from_utf8_lossy(name).trim_end_matches(";1").to_owned();
            if name == "." || name == ".." {
                continue;
            }
            return Some(IsoEntry {
                extent: u64::from(u32::from_le_bytes(record[2..6].try_into().ok()?)),
                size: u64::from(u32::from_le_bytes(record[10..14].try_into().ok()?)),
                name,
            });
        }
        None
    }
}

fn metadata_icon(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(value) = line.strip_prefix("Icon=") {
            let value = sanitize(value, 120)?;
            if value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
            {
                return Some(value);
            }
        }
    }
    None
}

fn parse_desktop(bytes: &[u8]) -> DesktopMetadata {
    let text = String::from_utf8_lossy(bytes);
    let mut metadata = DesktopMetadata::default();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "Name" if metadata.name.is_none() => metadata.name = sanitize(value, 120),
            "X-AppImage-ID" if metadata.native_id.is_none() => metadata.native_id = sanitize(value, 200),
            "X-AppImage-Version" if metadata.version.is_none() => metadata.version = sanitize(value, 64),
            _ => {}
        }
    }
    metadata
}

fn sanitize(value: &str, limit: usize) -> Option<String> {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect();
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>, AppImageError> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| AppImageError::new("unreadable", format!("cannot seek in the file: {error}")))?;
    let mut buffer = vec![0_u8; length];
    file.read_exact(&mut buffer)
        .map_err(|error| AppImageError::new("invalid_layout", format!("the file ended early: {error}")))?;
    Ok(buffer)
}
