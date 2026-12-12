#![cfg(feature = "flatpak")]

use libflatpak::prelude::*;

#[test]
fn the_system_libflatpak_binding_opens_the_user_installation() {
    let installation =
        libflatpak::Installation::new_user(Option::<&libflatpak::gio::Cancellable>::None).expect("user installation");
    let remotes = installation
        .list_remotes(Option::<&libflatpak::gio::Cancellable>::None)
        .expect("user remotes");
    let refs = installation
        .list_installed_refs(Option::<&libflatpak::gio::Cancellable>::None)
        .expect("installed refs");
    let arch = libflatpak::default_arch().expect("default arch");
    assert!(!arch.is_empty());
    // Empty is valid; this proof only requires a real binding call.
    let _ = (remotes.len(), refs.len());
    assert!(
        libflatpak::Transaction::for_installation(&installation, Option::<&libflatpak::gio::Cancellable>::None).is_ok()
    );
}
