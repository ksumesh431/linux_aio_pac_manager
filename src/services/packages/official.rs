//! Built-in official distribution repositories for automatic dependency
//! resolution of local packages. The signing keys are the distributions'
//! published archive keys, embedded here and pinned by the guest profiles.

use crate::services::packages::guest::GuestProfile;
use crate::services::packages::{apt, dnf};

const UBUNTU_KEY: &str = include_str!("../../../resources/official-keys/ubuntu-archive.asc");
const DEBIAN_KEY: &str = include_str!("../../../resources/official-keys/debian-archive.asc");
const FEDORA_KEY: &str = include_str!("../../../resources/official-keys/fedora-43-primary.asc");

#[must_use]
pub fn apt_source(profile: &GuestProfile) -> Option<apt::NormalizedAptSource> {
    let (base_url, key_id, key, components) = match profile.family.as_str() {
        "ubuntu" => (
            "https://archive.ubuntu.com/ubuntu/",
            "ubuntu-archive",
            UBUNTU_KEY,
            vec!["main".to_owned(), "universe".to_owned()],
        ),
        "debian" => (
            "https://deb.debian.org/debian/",
            "debian-archive",
            DEBIAN_KEY,
            vec!["main".to_owned(), "contrib".to_owned()],
        ),
        _ => return None,
    };
    let definition = apt::AptDefinition {
        kind: apt::KIND_APT.to_owned(),
        profile: profile.family.clone(),
        label: format!("Official {} repositories", profile.family),
        enabled: true,
        base_url: base_url.to_owned(),
        verification: apt::AptVerification {
            scheme: "profile".to_owned(),
            key_id: key_id.to_owned(),
            public_key: key.trim().to_owned(),
        },
        options: apt::AptOptions {
            suite: apt::suite_for(profile).to_owned(),
            components,
            architectures: vec![profile.guest_arch.clone()],
        },
    };
    apt::normalize(&definition).ok()
}

#[must_use]
pub fn dnf_source() -> Option<dnf::NormalizedDnfSource> {
    let definition = dnf::DnfSource {
        kind: dnf::KIND_DNF.to_owned(),
        profile: "fedora".to_owned(),
        label: "Official Fedora repositories".to_owned(),
        enabled: true,
        base_url: "https://dl.fedoraproject.org/pub/fedora/linux/releases/43/Everything/x86_64/os/".to_owned(),
        verification: dnf::DnfVerification {
            scheme: "profile".to_owned(),
            key_id: "fedora-43-primary".to_owned(),
            public_key: FEDORA_KEY.trim().to_owned(),
        },
        options: dnf::DnfOptions {
            release: "43".to_owned(),
            repo_id: "fedora".to_owned(),
            architectures: vec!["x86_64".to_owned()],
        },
    };
    dnf::normalize(&definition).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_sources_are_pinned_and_parse() {
        let ubuntu = apt_source(crate::services::packages::guest::apt_profile("ubuntu").unwrap()).unwrap();
        assert_eq!(ubuntu.key_id, "ubuntu-archive");
        assert!(ubuntu.public_key.contains("BEGIN PGP PUBLIC KEY BLOCK"));
        assert_eq!(ubuntu.suite, "noble");
        let fedora = dnf_source().unwrap();
        assert_eq!(fedora.key_id, "fedora-43-primary");
        assert_eq!(fedora.release, "43");
        assert!(fedora.public_key.contains("BEGIN PGP PUBLIC KEY BLOCK"));
    }
}
