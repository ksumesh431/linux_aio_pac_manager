//! Reviewed cross-source identity registry for catalog grouping.
//!
//! A name, icon or fuzzy score never proves equivalence. Entries are deliberately
//! small, versioned and keyed by a pinned source identity plus the native package
//! identity. A custom source cannot join a group by copying a display name.

use crate::services::library::sha256_hex;

pub const REGISTRY_VERSION: i64 = 2;

#[derive(Debug, Clone, Copy)]
struct Entry {
    endpoint_key: &'static str,
    profile: &'static str,
    native_id: &'static str,
    channel: &'static str,
    arch: &'static str,
    canonical_id: &'static str,
    edition: &'static str,
    release_line: &'static str,
    group_channel: &'static str,
    display_name: &'static str,
    summary: &'static str,
    auto_allowed: bool,
    fingerprint: Option<&'static str>,
}

/// Reviewed entries. The two fixture pairs are the installed lab proof; the
/// official Debian/Ubuntu `gedit` pair is the real-publisher record.
const ENTRIES: &[Entry] = &[
    Entry {
        endpoint_key: "2d6f19b389eb989f13ac46fe9e1f6116652f3d32aa350dcf56b49e4cc8280ea6",
        profile: "debian",
        native_id: "desk-clock",
        channel: "trixie",
        arch: "amd64",
        canonical_id: "org.example.desk-clock",
        edition: "gtk",
        release_line: "stable",
        group_channel: "stable",
        display_name: "Desk Clock",
        summary: "A clock application offered by the Debian and Ubuntu fixtures.",
        auto_allowed: true,
        fingerprint: None,
    },
    Entry {
        endpoint_key: "43403883f110a45a3e34bf2e4e19d52ddb9aa4c23f39ccb8e5ed157515493863",
        profile: "ubuntu",
        native_id: "desk-clock",
        channel: "noble",
        arch: "amd64",
        canonical_id: "org.example.desk-clock",
        edition: "gtk",
        release_line: "stable",
        group_channel: "stable",
        display_name: "Desk Clock",
        summary: "A clock application offered by the Debian and Ubuntu fixtures.",
        auto_allowed: true,
        fingerprint: None,
    },
    Entry {
        endpoint_key: "c6dc152a2d6a23bd0eb2b26d8e96a9c9c337331340510de37dc2cdf97e217842",
        profile: "debian",
        native_id: "gedit",
        channel: "trixie",
        arch: "amd64",
        canonical_id: "org.gnome.gedit",
        edition: "gtk",
        release_line: "stable",
        group_channel: "stable",
        display_name: "gedit",
        summary: "GNOME text editor.",
        auto_allowed: true,
        fingerprint: None,
    },
    Entry {
        endpoint_key: "e18530bc62d361b106ca9af4d99a3be5a9a63bf48c543c68e51d3032acd4a5d5",
        profile: "ubuntu",
        native_id: "gedit",
        channel: "noble",
        arch: "amd64",
        canonical_id: "org.gnome.gedit",
        edition: "gtk",
        release_line: "stable",
        group_channel: "stable",
        display_name: "gedit",
        summary: "GNOME text editor.",
        auto_allowed: true,
        fingerprint: None,
    },
    Entry {
        endpoint_key: "f997338706f1a98acd4c1ad28751e361a69c360067319f2989f164c25a21f6d2",
        profile: "portable",
        native_id: "org.example.Clock",
        channel: "stable",
        arch: "x86_64",
        canonical_id: "org.example.clock",
        edition: "portable",
        release_line: "stable",
        group_channel: "stable",
        display_name: "Clock",
        summary: "Fixture portable clock offered by two controlled origins.",
        auto_allowed: true,
        fingerprint: Some("61ffe62a475c1334e4b3de46026609d4cdf1e11093081c4547530a69608248e2"),
    },
    Entry {
        endpoint_key: "33750be62360aeef1d036f83a9c437798df6f9699870da69da44c90e6fd8490a",
        profile: "portable",
        native_id: "org.example.Clock",
        channel: "stable",
        arch: "x86_64",
        canonical_id: "org.example.clock",
        edition: "portable",
        release_line: "stable",
        group_channel: "stable",
        display_name: "Clock",
        summary: "Fixture portable clock offered by two controlled origins.",
        auto_allowed: true,
        fingerprint: Some("61ffe62a475c1334e4b3de46026609d4cdf1e11093081c4547530a69608248e2"),
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub app_key: String,
    pub group_name: String,
    pub group_summary: Option<String>,
    pub canonical_id: Option<String>,
    pub edition: Option<String>,
    pub release_line: Option<String>,
    pub auto_allowed: bool,
    pub registry_version: i64,
}

/// Classify one offer against the reviewed registry.
#[allow(clippy::too_many_arguments)]
pub fn classify(
    source_endpoint_key: &str,
    source_key: &str,
    provider: &str,
    profile: &str,
    native_id: &str,
    arch: &str,
    channel: &str,
    display_name: &str,
    summary: Option<&str>,
) -> Classification {
    if let Some(entry) = ENTRIES.iter().find(|entry| {
        entry.endpoint_key == source_endpoint_key
            && entry.profile == profile
            && entry.native_id == native_id
            && entry.channel == channel
            && entry.arch == arch
    }) {
        return Classification {
            app_key: tuple_hash(&["group-v1", entry.canonical_id, entry.edition, arch, entry.group_channel]),
            group_name: entry.display_name.to_owned(),
            group_summary: Some(entry.summary.to_owned()),
            canonical_id: Some(entry.canonical_id.to_owned()),
            edition: Some(entry.edition.to_owned()),
            release_line: Some(entry.release_line.to_owned()),
            auto_allowed: entry.auto_allowed,
            registry_version: REGISTRY_VERSION,
        };
    }
    Classification {
        app_key: tuple_hash(&["single-v1", source_key, profile, provider, native_id, arch, channel]),
        group_name: display_name.to_owned(),
        group_summary: summary.map(str::to_owned),
        canonical_id: None,
        edition: None,
        release_line: None,
        auto_allowed: false,
        registry_version: REGISTRY_VERSION,
    }
}

/// Expected pinned verification-key fingerprint for an approved reviewed entry, if one is recorded.
#[must_use]
pub fn approved_fingerprint(
    source_endpoint_key: &str,
    profile: &str,
    native_id: &str,
    arch: &str,
    channel: &str,
) -> Option<&'static str> {
    ENTRIES
        .iter()
        .find(|entry| {
            entry.endpoint_key == source_endpoint_key
                && entry.profile == profile
                && entry.native_id == native_id
                && entry.channel == channel
                && entry.arch == arch
        })
        .and_then(|entry| entry.fingerprint)
}

/// Whether an app key is a reviewed cross-source group rather than a single source.
#[must_use]
pub fn is_group_key(app_key: &str) -> bool {
    ENTRIES.iter().any(|entry| {
        tuple_hash(&[
            "group-v1",
            entry.canonical_id,
            entry.edition,
            entry.arch,
            entry.group_channel,
        ]) == app_key
    })
}

fn tuple_hash(parts: &[&str]) -> String {
    let mut value = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            value.push('\0');
        }
        value.push_str(part);
    }
    sha256_hex(value)
}
