//! Compare an installed app with what its own package manager reports now.
//!
//! Flatpak and the host package manager may update an app without this manager.
//! The same identity at another version is still the same app.

use crate::services::library::Locator;
use crate::services::packages::host::{HostManager, NativeError, NativePackage};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    /// Same app, same version.
    Exact,
    /// Same app at another version. Holds the version or commit found now.
    Updated(String),
    /// The package manager answered that the app is not installed.
    Absent(&'static str),
    /// Something with this name is installed, but it is not the recorded app.
    Different(&'static str),
    /// The package manager could not answer. This never means the app is gone.
    Unavailable(&'static str),
}

/// Problems that leave only the manager's own record to remove.
pub const RECORD_ONLY: [&str; 8] = [
    "missing_ref",
    "missing_package",
    "missing_image",
    "different_origin",
    "different_manager",
    "different_architecture",
    "different_image",
    "invalid_receipt",
];

/// Compare a recorded host package with the host package database.
pub fn host(recorded: &Locator, manager: &HostManager, found: Result<Option<NativePackage>, NativeError>) -> Observed {
    let Locator::Native {
        manager: recorded_manager,
        version,
        arch,
        ..
    } = recorded
    else {
        return Observed::Different("invalid_locator");
    };
    if manager.id() != recorded_manager {
        return Observed::Different("different_manager");
    }
    match found {
        Err(error) => Observed::Unavailable(error.code),
        Ok(None) => Observed::Absent("missing_package"),
        Ok(Some(found)) if found.arch != *arch => Observed::Different("different_architecture"),
        Ok(Some(found)) if found.version == *version => Observed::Exact,
        Ok(Some(found)) => Observed::Updated(found.version),
    }
}

/// Compare a recorded user Flatpak ref with the origin and commit installed now.
pub fn flatpak(recorded: &Locator, found: Result<Option<(String, String)>, &'static str>) -> Observed {
    let Locator::Flatpak { origin, commit, .. } = recorded else {
        return Observed::Different("invalid_locator");
    };
    match found {
        Err(code) => Observed::Unavailable(code),
        Ok(None) => Observed::Absent("missing_ref"),
        Ok(Some((found_origin, _))) if found_origin != *origin => Observed::Different("different_origin"),
        Ok(Some((_, found_commit))) if found_commit == *commit => Observed::Exact,
        Ok(Some((_, found_commit))) => Observed::Updated(found_commit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(version: &str, arch: &str) -> Result<Option<NativePackage>, NativeError> {
        Ok(Some(NativePackage {
            version: version.to_owned(),
            arch: arch.to_owned(),
        }))
    }

    #[test]
    fn a_host_package_keeps_its_identity_across_versions() {
        let recorded = Locator::Native {
            manager: "pacman".to_owned(),
            package: "desk-clock".to_owned(),
            version: "1.0-1".to_owned(),
            arch: "x86_64".to_owned(),
            entry_id: "e".repeat(32),
            executable: vec!["/usr/bin/desk-clock".to_owned()],
        };
        let see = |found| host(&recorded, &HostManager::Pacman, found);
        assert_eq!(see(package("1.0-1", "x86_64")), Observed::Exact);
        assert_eq!(see(package("2.0-1", "x86_64")), Observed::Updated("2.0-1".to_owned()));
        assert_eq!(see(package("0.9-1", "x86_64")), Observed::Updated("0.9-1".to_owned()));
        assert_eq!(
            see(package("1.0-1", "any")),
            Observed::Different("different_architecture")
        );
        assert_eq!(see(Ok(None)), Observed::Absent("missing_package"));
        assert_eq!(
            see(Err(NativeError::new("host_query_failed", "unreadable"))),
            Observed::Unavailable("host_query_failed")
        );
        let other = HostManager::Dnf5 {
            release: "43".to_owned(),
        };
        assert_eq!(
            host(&recorded, &other, package("1.0-1", "x86_64")),
            Observed::Different("different_manager")
        );
    }

    #[test]
    fn a_flatpak_keeps_its_identity_only_from_the_same_origin() {
        let recorded = Locator::Flatpak {
            scope: "user".to_owned(),
            reference: "app/org.example.Clock/x86_64/stable".to_owned(),
            origin: "flathub".to_owned(),
            commit: "a".repeat(64),
        };
        let found = |origin: &str, commit: &str| Ok(Some((origin.to_owned(), commit.repeat(64))));
        assert_eq!(flatpak(&recorded, found("flathub", "a")), Observed::Exact);
        assert_eq!(
            flatpak(&recorded, found("flathub", "b")),
            Observed::Updated("b".repeat(64))
        );
        assert_eq!(
            flatpak(&recorded, found("other", "a")),
            Observed::Different("different_origin")
        );
        assert_eq!(flatpak(&recorded, Ok(None)), Observed::Absent("missing_ref"));
        assert_eq!(
            flatpak(&recorded, Err("provider_unavailable")),
            Observed::Unavailable("provider_unavailable")
        );
    }
}
