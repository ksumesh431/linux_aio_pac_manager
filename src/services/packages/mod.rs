pub mod apk;
pub mod appimage;
pub mod apt;
pub mod archive;
pub mod aur;
pub mod desktop;
pub mod dnf;
#[cfg(feature = "flatpak")]
pub mod flatpak;
pub mod guest;
pub mod host;
pub mod official;
pub mod openpgp;
pub mod pacman;
pub mod slackware;
pub mod xbps;

pub use appimage::{
    AppImageError, AppImageInfo, DesktopMetadata, FUSE_DEVICE, ImageKind, exec_allowed, filesystem_allows_exec,
    fuse_available, inspect,
};
pub use archive::{
    ArchiveEntry, ArchiveError, ArchiveLimits, ArchiveMetadata, ArchivePreview, Compression, EntryKind, Inventory,
    InventoryEntry, TarMarkers,
};
