//! Built-in official distribution repositories for automatic dependency
//! resolution of local packages. The signing keys are the distributions'
//! published archive keys, embedded here and pinned by the guest profiles.

use crate::services::packages::guest::GuestProfile;
use crate::services::packages::{apt, dnf, pacman};

const UBUNTU_KEY: &str = include_str!("../../../resources/official-keys/ubuntu-archive.asc");
const DEBIAN_KEY: &str = include_str!("../../../resources/official-keys/debian-archive.asc");
const FEDORA_KEY: &str = include_str!("../../../resources/official-keys/fedora-43-primary.asc");

/// Pinned hashes of the Arch Linux distribution keyring files shipped by the
/// pinned Arch guest image. They are verified inside the guest before any
/// official package signature is trusted.
pub const ARCH_KEYRING_FILES: [(&str, &str); 3] = [
    (
        "archlinux.gpg",
        "a7804aae7f882b823d70018534bda27d0271f9c689871017fdc4469fb19a1be8",
    ),
    (
        "archlinux-trusted",
        "384c7daf07a89ec6610859142b009ca5c0b3062ed3ab2d3c50629fef9d002e8f",
    ),
    (
        "archlinux-revoked",
        "aafbc33d6be7e200dd6226dbb467623a38a00db431826258bccfaf5cebfef6a1",
    ),
];

const FEDORA_UPDATES: &str = "https://dl.fedoraproject.org/pub/fedora/linux/updates/43/Everything/x86_64/";
const ARCH_MIRROR: &str = "https://geo.mirror.pkgbuild.com/";

#[must_use]
pub fn apt_source(profile: &GuestProfile) -> Option<apt::NormalizedAptSource> {
    let (base_url, key_id, key, components) = match profile.family.as_str() {
        "ubuntu" => (
            "https://archive.ubuntu.com/ubuntu/",
            "ubuntu-archive",
            UBUNTU_KEY,
            ["main", "universe", "restricted", "multiverse"]
                .map(str::to_owned)
                .to_vec(),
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

/// The suites a guest reads from the official archive. The pinned Ubuntu image already
/// contains updated libraries, so the release suite alone cannot satisfy packages that
/// need the matching version of one of them.
#[must_use]
pub fn apt_guest_suites(family: &str, suite: &str) -> String {
    match family {
        "ubuntu" => format!("{suite} {suite}-updates {suite}-security"),
        _ => suite.to_owned(),
    }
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
    let mut source = dnf::normalize(&definition).ok()?;
    // A normal Fedora system reads the updates repository too. It is signed with the same key.
    source.repo_file.push_str(&format!(
        "\n[updates]\nname=AIO Official Fedora updates\nbaseurl={FEDORA_UPDATES}\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=0\nskip_if_unavailable=0\ngpgkey=file://{}\nmetadata_expire=0\n",
        source.key_path
    ));
    Some(source)
}

#[must_use]
pub fn pacman_source() -> Option<pacman::NormalizedPacmanSource> {
    let base_url = ARCH_MIRROR.to_owned();
    let repo_id = "extra".to_owned();
    let architectures = vec!["x86_64".to_owned()];
    let release = "rolling".to_owned();
    let key_id = "arch-keyring".to_owned();
    let pacman_conf = "[options]\nArchitecture = x86_64\nSigLevel = Optional DatabaseOptional TrustAll\nGPGDir = /home/ubuntu/aio/gnupg\nCacheDir = /home/ubuntu/aio/cache\nLogFile = /home/ubuntu/aio/pacman.log\nHookDir = /home/ubuntu/aio/hooks\n\n[core]\nServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n\n[extra]\nServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n".to_owned();
    let endpoint_key = crate::services::library::sha256_hex(
        format!(
            "source-v1\0{}\0arch\0{base_url}\0{repo_id}\0x86_64",
            pacman::KIND_PACMAN
        )
        .as_bytes(),
    );
    let cache_key = crate::services::library::sha256_hex(
        format!("pacman-cache-v1\0arch\0{base_url}\0{repo_id}\0x86_64").as_bytes(),
    );
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": pacman::PROFILE_ARCH,
        "base_url": base_url,
        "options": {
            "repo_id": repo_id,
            "architectures": architectures,
            "release": release,
            "repos": ["core", "extra"],
        }
    }))
    .ok()?;
    let fingerprint = ARCH_KEYRING_FILES[0].1.to_owned();
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": "profile",
        "key_id": key_id,
        "public_key": "",
        "fingerprint": fingerprint,
        "keyrings": ARCH_KEYRING_FILES.iter().map(|(name, sha256)| serde_json::json!({"name": name, "sha256": sha256})).collect::<Vec<_>>(),
    }))
    .ok()?;
    Some(pacman::NormalizedPacmanSource {
        profile: pacman::PROFILE_ARCH.to_owned(),
        label: "Official Arch repositories".to_owned(),
        enabled: true,
        base_url,
        repo_id,
        architectures,
        release,
        key_id: key_id.clone(),
        public_key: String::new(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        pacman_conf,
        key_path: format!("/home/ubuntu/aio/keyrings/{key_id}.asc"),
        trust: pacman::TRUST_OFFICIAL.to_owned(),
        metadata_trust: pacman::METADATA_TRANSPORT.to_owned(),
        official: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_sources_are_pinned_and_parse() {
        let ubuntu = apt_source(crate::services::packages::guest::apt_profile("ubuntu").unwrap()).unwrap();
        assert_eq!(ubuntu.key_id, "ubuntu-archive");
        assert_eq!(ubuntu.components, ["main", "multiverse", "restricted", "universe"]);
        assert!(ubuntu.public_key.contains("BEGIN PGP PUBLIC KEY BLOCK"));
        assert_eq!(ubuntu.suite, "noble");
        let suites = apt_guest_suites(&ubuntu.profile, &ubuntu.suite);
        let deb822 = apt::guest_deb822(&apt::GuestSource {
            key_id: &ubuntu.key_id,
            base_url: &ubuntu.base_url,
            suite: &suites,
            components: &ubuntu.components,
            architectures: &ubuntu.architectures,
            public_key: &ubuntu.public_key,
        });
        assert!(deb822.contains("\nSuites: noble noble-updates noble-security\n"));
        let fedora = dnf_source().unwrap();
        assert_eq!(fedora.key_id, "fedora-43-primary");
        assert_eq!(fedora.release, "43");
        assert!(fedora.public_key.contains("BEGIN PGP PUBLIC KEY BLOCK"));
        assert_eq!(fedora.repo_file.matches("gpgcheck=1\n").count(), 2);
        assert!(fedora.repo_file.contains("[fedora]\n"));
        assert!(fedora.repo_file.contains("[updates]\n"));
        let arch = pacman_source().unwrap();
        assert!(arch.official);
        assert_eq!(arch.trust, pacman::TRUST_OFFICIAL);
        assert_eq!(arch.metadata_trust, pacman::METADATA_TRANSPORT);
        assert!(arch.pacman_conf.contains("[core]"));
        assert!(arch.pacman_conf.contains("[extra]"));
    }
}
