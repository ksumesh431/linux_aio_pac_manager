# 08 · APX-like subsystems and distro adapters

[Architecture decision D05](02-architecture.md#decision-record) · [Source schemas](09-repositories.md#source-definitions) · [Adapter contract](07-intake.md#shared-provider-contract)

## Execution model

[APX](https://github.com/Vanilla-OS/apx) describes package managers, stacks and managed subsystems. The required outcome here is a desktop app from a different distribution running on the same host. Use a compiled **manager adapter**, a pinned **profile**, and a rootless **app image**. This is a proposed design, not a claim of APX command or data compatibility.

| Resource | Scope | Lifetime and ownership |
|---|---|---|
| Profile definition | `debian`, `ubuntu`, `fedora`, `arch`, `alpine`, `void`, `slackware` + release/snapshot + arch + ABI | Version-controlled typed data: supported manager/version, signed base image digest, expected release, default signed source policy, GUI dependencies, executable paths, supported metadata schema. Never a template of commands from a URL. |
| Base image | Profile digest | Fetched once on demand after disclosing missing bytes, share immutable base layers, never start it just to render the UI. Validate the image publisher and digest. No mutable `latest` reference at execution. |
| Resolver | One operation | Disposable rootless container from the exact base. Receives only generated source definitions and a read-only staged file if needed. Uses native metadata/solver tools without installing the app or running its scripts. |
| Installer | One confirmed operation | Fresh or verified unchanged disposable guest with no desktop session or host home. Native package tools build the approved state. Commit a labeled derived OCI image without mounts/volumes. |
| Installed copy | One immutable installation key | Exact derived image ID, package identity, profile digest, entry description and private home reference. No shared mutable distro package database between apps. |
| Runtime | One explicit launch | Short-lived non-root application container from the installed image, private persistent app home and negotiated display integration. Stop/remove the container after exit. No idle fleet of containers. |
| AUR builder | One reviewed build graph | Disposable Arch builder, separate from resolver, installer and GUI runtime. Only verified output packages cross into installer. |

**Changed by [D40](02-architecture.md#decision-record).** The **Runtime** row describes the original design. Guest apps now run in one persistent container per app that keeps running after the app closes and mounts the host `$HOME`. [S30](work/06-updates.md#s30) revises the guest update design for this before any guest update is built.

This trades per-app filesystem changes for clean removal and simpler conflict recovery. Quantify base, per-app delta and duplicate dependencies. Prove actual sharing/cleanup before relying on storage estimates. Do not treat a container with broad host integration as a security boundary; [Distrobox documents this trade-off](https://distrobox.it/).

## Profile bring-up

**S11** proves the runtime using a purpose-built inert GUI test package. **S12 onward** bind real profiles individually. For each release keep a versioned record in the owning adapter or a small typed resource under `resources/` when data warrants it:

```text
ProfileV1 {
  id, release, hostArch, guestArch, family, managerVersionRange,
  baseReference, baseSha256, publisherPolicyId, baseDownloadBytes,
  expectedOsId, supportedRepoKinds[], defaultSources[], nativeKeyIds[],
  resolverProtocolVersion, guiFeatures[], verifiedTestImageDigest
}
```

1. Select a maintained release with a published OCI base or a reproducibly built minimal profile base. Record exact digest, provenance, licensing, manager version and pinned test mirror snapshot in the evidence. Provide both Debian and Ubuntu; never decide just from the host distro or `.deb` suffix.
2. Check local rootless Podman availability, compatible version, local storage, user namespace mapping, resource controls and free space. Deny remote engines, administrator/privileged mode and host package-manager fallback. A missing prerequisite disables only the affected profiles. Do not change system configuration from the manager.
3. Read the pinned image's OS release, package tools, trust roots and required user-mode GUI libraries within a disposable guest. Reject mismatch. Record an installed capability result keyed by profile digest/runtime version. Re-probe on meaningful changes, not every keypress.
4. Some plans require a large base before exact solving. If absent, present **Prepare [profile] · N MiB** as a separate explicit choice for the disclosed base download. Fetch only the pinned shared image, journal this cache effect and verify provenance. Re-enter `planning` for the package. Declining never installs the app. An incomplete base is ineligible for offline operation.
5. Verify the profile can run test GTK and Qt apps on Xorg and Wayland, including a host with different package family. Record unsupported graphics/portal cases. If the real session cannot be integrated with bounded permissions, stop that profile's gate; do not grant the guest unrestricted host access.

## Guest lifecycle

### Resolve

- Build a `GuestSpec` from the pinned profile, current enabled source configs and a random operation label. Only compiled actions may create an argument vector: `inspect`, `resolve`, `fetch`, `install`, `query`, `list_entries`, `launch`, `remove_owned`. Choose trusted executable locations; pass arguments separately through the [runner](11-validation.md#process-boundary). Run distro tools, including XBPS and pkgtools, only in their matching guests.
- Start with the profile's signed base repositories. Add the selected enabled source and only explicitly permitted dependency repositories for that profile/release. Materialize adapter-owned config files inside the disposable guest, validate signing material in scope, use fixed read-only input names, and keep the host's package config untouched. Record source revisions for **all** dependencies.
- Check the actual guest package database and reject base package replacement, kernel/service/driver requests, architecture mismatch, dependency conflicts, requested removals and unsupported scripts requiring host privileges. Use the native solver; never implement a second dependency solver with string matching.
- Pin package, epoch/version/release, architecture, source and repository generation. Produce the canonical transaction digest, added/changed packages, downloaded and installed sizes, baseline image digest, warnings and expected entry. Mark unknowns explicitly. If a source cannot constrain an exact transaction, do not auto-select it. Require a new review on any material drift.

### Install and observe

1. Revalidate the source/solver snapshot and locks. Use verified cached artifacts where possible, fetch other expected bytes with pinned checksums/signatures and journal verified inputs. Ensure network-independent application of the resolved set where the native tool supports it. A timeout fetching metadata must not lead to unsigned package use.
2. Run the native installation within the isolated rootless guest only after confirmation. Container-local package administration is confined to that guest. No host home, display sockets, session bus, runtime engine socket, host `/etc`, inherited secrets or broad writable bind mount during installation. Keep package hooks confined to the guest and enforce deadlines/resource limits.
3. Query the resulting installed identities and dependency set independently. Read desktop entries belonging to the selected package, not every entry in the base. Filter `NoDisplay`, hidden, non-application, invalid `TryExec`, unrecognized commands or unsafe actions. Accept a direct fixed executable from the selected package with reviewed literal arguments; remove unsupported file/URL field codes. A wrapper, shell expression or dynamic interpreter needs an explicitly supported profile mapping. Never execute its entry on the host.
4. For multiple choices show only validated entry IDs. If entry discovery requires installed files, inspect the verified staged package's file list during planning. If a new ambiguity is discovered only after isolated guest install, retain it as private scratch, discard or pause before publication and require a new review. No arbitrary “custom command” field.
5. Stop the installer and create an image via the runtime's documented image-commit operation, excluding mounted volumes, transient input, caches, runtime variables and secrets. Tag/label by manager, profile digest, operation and installation; record exact immutable image ID. Verify labels, package identity and mapped entry again in a fresh inspection container from that image. Remove only the known transient installer after observing the output. Publish using [I4–I6](04-operations.md#install).
6. Reconciliation looks up exact owned transient labels and image ID. Label mismatch, inaccessible engine or external consumer means `needs_repair` or `in_use`. Do not treat an empty global search or old tag as proof of absence.

### Launch and remove

- Use [rootless Podman runtime semantics](https://docs.podman.io/en/latest/markdown/podman-run.1.html) and [image commit semantics](https://docs.podman.io/en/latest/markdown/podman-commit.1.html). Run the verified image by ID, no implicit pull. Use a mapped non-root user, e.g. tested `keep-id` semantics, private writable `HOME` at `D/user-data/<installationKey>/`, temporary runtime space and the validated guest executable. Use the desktop user's locale and theme preferences where available.
- Wayland: target the current local display through the necessary per-session socket and correct user/runtime ownership. Xorg: use the current authorized local display and desktop-supported X11 integration. XWayland is a separate fallback for X11-only apps. Do not make a global host display-policy change. Do not force `GDK_BACKEND` or `QT_QPA_PLATFORM` in ordinary launches. Verify which backend actually presented each test window.
- Supply file access through supported desktop portals or explicitly selected document grants. Use the smallest tested desktop-service interface for dialogs, theme, audio or notifications. Scope by profile; no default whole home, entire runtime directory, host D-Bus or device passthrough. If an app requires an unsupported integration, report the limitation before claiming support. Test both GTK and Qt dialogs and focus.
- Keep active instance IDs and labels for observation. On removal verify no running instance or foreign reference. Remove only the exact derived image created by this installation, using a no-force, no-wide-prune policy. Re-observe absence of that ID and its managed entry. The app's package database is inside its private image, so there is no shared guest uninstall transaction or host package to remove. Preserve the private app home and shared base layers.

## Family adapters

Tool names below identify operations to implement **inside the guest**. At each card pin the actual supported version and check its manual and captured output. Assert exact generated arguments and parse fixtures for that version. Do not guess switches, rely on translated progress prose or disable signature checks to get a green test.

### Debian and Ubuntu

**S12–S13 · `packages/apt.rs` · [APT trust](https://manpages.debian.org/stable/apt/apt-secure.8.en.html)**

- Inspect an ar package's control metadata with a non-executing Debian reader (`dpkg-deb` field and content queries). Read Package, Version including epoch, Architecture, Depends, Pre-Depends and installed size. `amd64` maps to `x86_64`; `all` still requires compatible dependencies. Origin cannot be inferred reliably from the extension. Show all proven compatible profiles when more than one fits.
- APT sources are profile-specific deb822 records: HTTPS URI, suite, components, architecture and scoped `Signed-By` key. Verify the signed Release/InRelease → Packages index → artifact digest chain and validity dates. A local DEB without such provenance is a manual local input, not authenticated by the package name.
- Use the supported native APT resolver for a staged local package or exact `package=version`. Capture the planned versions and origins and reject removals and changes outside the approved set. Verify with installed `dpkg-query` status, package, version and architecture; use the package file list for desktop entries. Test held/conflicting dependencies, wrong suite and mismatched epoch.
- Ubuntu gets separate image, release, trusted keys, sources and cache. A Debian source cannot be assigned to Ubuntu by merely changing a label. Test the same `.deb` with one viable profile, two viable profiles and no viable profile. Require a visible decision for the ambiguous case.

### Fedora

**S14 · `packages/dnf.rs` · [DNF5 repoquery](https://dnf5.readthedocs.io/en/latest/commands/repoquery.8.html)**

- Read RPM header and signature information without installing. Distinguish binary from source RPM. Normalize `x86_64`/`noarch`, preserve epoch including a defined absent-epoch rule, version and release. Query enabled repositories via a documented DNF5 query format with explicit fields.
- Render an adapter-owned repo ID, fixed HTTPS base, release and architecture. Enforce trusted package keys and configured metadata verification. Do not claim signed repodata when only packages are signed; record actual trust level and exclude insufficiently authenticated metadata from auto-selection.
- Resolve exact NEVRA with DNF5's supported transaction mechanism, inspect the full change set and verify package signatures. Reject unexplained erasures or replacements. Recheck using RPM installed query and file ownership; verify the chosen repo's artifact, not merely a matching name. Test different epochs, wrong key, repo conflict, `noarch` and missing dependencies.

### Arch

**S15 · `packages/pacman.rs` · [pacman](https://man.archlinux.org/man/pacman.8.en) · [configuration](https://man.archlinux.org/man/pacman.conf.5.en)**

- Confirm `.PKGINFO` and package format via native package-file query, with full `pkgver-pkgrel`, epoch and arch. Do not generic-extract an Arch package. Use typed server endpoints, pinned Arch keyring and policy-aware database/package signature checks.
- Resolve local upgrade/install and repository sync operations against a coherent base and repository snapshot. Use supported print/query format or a native library to obtain the precise transaction. Arch does not support arbitrary partial upgrades. When a new coherent base is required, request profile refresh and replan rather than forcing a mixed state.
- Preserve version comparison in pacman semantics. Distinguish official binary, separately signed custom package, local manual package and AUR-built output. Apply the approved transaction and verify through the installed database and package-owned file list. Test invalid signatures, stale databases, package file mistaken for tar, and same slot from AUR.

### AUR

**S16 · `packages/aur.rs` · [recipe model](https://wiki.archlinux.org/title/Arch_User_Repository) · [AUR metadata](https://wiki.archlinux.org/title/Aurweb_RPC_interface)**

1. Model AUR as a **recipe source**, not a binary pacman repository. Sync published bulk metadata when feasible, bounded and conditional. Respect service limits; do not call RPC per keystroke. Preserve package base, split names, version, maintainer status and snapshot identity. Mark `recipe` trust, manual-only.
2. Accept a staged official-style snapshot or fetch the selected snapshot and pin its SHA-256. Apply archive containment rules. Parse `.SRCINFO` as data; compare package base, architectures, outputs, declared source inputs, checksums, dependencies and related files. Do **not** source the PKGBUILD or run `makepkg`, including metadata generation, in preview.
3. Display readable contents of `PKGBUILD`, install files, patches and other recipe files. Block unsupported binary recipe helpers, unpinned changing sources and unverifiable required inputs. Expose split-output choices. Resolve official Arch dependencies first. For AUR-only dependencies build a bounded acyclic graph of individually pinned and reviewed recipes, or reject with the exact unsupported dependency. No silent recursive installs.
4. Bind acknowledgement `reviewed_recipe` to the full recipe/file graph digest. If bytes, outputs or dependency plan change, discard the approval. Use a disposable rootless Arch builder without host home, display, engine socket or session access. Provision verified build dependencies inside it, then run native `makepkg` as an unprivileged build user. Restrict the build to the approved inputs and resource limits; keep tests enabled where required by the recipe. Absence of enforceable isolation is `provider_unavailable`.
5. Treat all outputs as new untrusted package files. Read package metadata again, compare selected name/version/arch and full dependency set, hash the output and retain the build provenance. Reject unexpected changes rather than installing a newly named or unreviewed package. Move only the selected checked output and approved dependencies into a fresh Arch installer. Never launch from the builder.
6. Follow pacman read-back and guest launch/removal rules. Store recipe digest, output digest and installed package identity in the receipt. Clean builder-only scratch and report bounded, redacted errors. Exercise build failure, interruption, changed recipe, split package, dependency cycle and local-vs-catalog equivalence.

### Alpine

**S17 · `packages/apk.rs` · [apk-tools manual](https://man.archlinux.org/man/apk.8.en)**

- Pin the actual Alpine release and apk-tools format version. Verify package and index with its native trusted keys. Use the native metadata/query capability for that version, not a generic gzip assumption. Reject Android ZIP/APK, foreign signatures, incompatible ABI or architecture.
- Use only the configured branch, repository components and musl-based guest. Resolve the exact version/architecture, validate native signatures and dependencies, then inspect the installed package, files and entry with the native database. Never load musl binaries directly on the host. Demonstrate both repository and local package paths.

### Void XBPS

**S17.a · `packages/xbps.rs` · [Void repositories](https://docs.voidlinux.org/xbps/repositories/index.html) · [local indexes](https://docs.voidlinux.org/xbps/advanced-usage.html) · [install](https://man.voidlinux.org/xbps-install.1) · [query](https://man.voidlinux.org/xbps-query.1)**

1. **Target.** Pin a Void rolling snapshot, base digest, XBPS tool versions, repository keys and the x86-64 **glibc** ABI. Match native `x86_64`; accept `noarch` only when the payload and all dependencies fit that guest. `x86_64-musl` needs a different profile, keys/indices and test run. Do not silently normalize it to glibc or route it through Alpine.
2. **Local input.** After [archive dispatch](07-intake.md#archive-dispatch), validate `props.plist` and `files.plist` as bounded data. Compare the native `pkgver` (including `_revision`), architecture, installed size, dependencies, file list and script presence. For example, `desk-clock-1.2_3.x86_64.xbps` must resolve to `desk-clock`, `1.2_3`, `x86_64`. A renamed file cannot override the embedded identity. Require a real zstd sample and test each additional claimed encoding. An unsupported codec (e.g. LZ4 without a reader) stops intake. Exclude source templates and `xbps-src` builds.
3. **Stage the selected file.** XBPS consumes an indexed package. In the disposable resolver build a private, one-package repository with `xbps-rindex` from the staged bytes under the validated native basename. Compare the indexed identity and SHA-256 to intake. Use it only for that exact target; resolve dependencies from approved signed repositories. An unauthenticated local file requires `local_origin`. Never copy an unverified remote into a local index to bypass native verification.
4. **Published offers.** Verify the profile's architecture-specific repodata pin and native package signatures per [source policy](09-repositories.md#void-and-slackware-verification). Keep the repository, ABI, index generation, full `pkgver` and package digest together. No first-use key prompts, global key import or automatic enabling of additional subrepositories.
5. **Resolve and apply.** Use the pinned native dry-run transaction for the exact local or repository version. Record each action, chosen dependency, origin and cost. Block unresolved libraries, provider substitutions, downgrades, removals, forced updates of the base and incompatible rolling snapshots. Recheck the entire set and file pins before `xbps-install` in the installer. `INSTALL`/`REMOVE` scripts are inert during inspection and resolution.
6. **Observe.** In a fresh container use `xbps-query` against the installed database, not the repository, to check configured state, name, `pkgver`, architecture, dependency set, file ownership and the selected executable. Compare the original artifact pin with the installation input. Publish a [guest locator](03-storage.md#receipt). Launch and remove by [image ID](#launch-and-remove); never run a host `xbps-remove`.

### Slackware

**S17.b · `packages/slackware.rs` · [package anatomy and pkgtools](https://docs.slackware.com/slackware:package_management_hands_on) · [release tree](https://docs.slackware.com/slackware:readmes) · [slackpkg](https://slackpkg.org/documentation.html)**

1. **Target.** Pin one stable Slackware64 release, base image, supported `pkgtools`/`slackpkg` versions, release signing fingerprint and known GTK/Qt runtime inventory. Bind the release to the source. Do not mix `current`, third-party trees or another release into the base.
2. **Package identity.** Require [reserved Slackware layout](07-intake.md#archive-dispatch) and gzip `.tgz` or xz `.txz`. Split the **last three** hyphens of the original safe basename into version, architecture and build, preserving hyphens in the name and the full build tag. `desk-clock-1.2-x86_64-2.txz` means `desk-clock`, `1.2`, `x86_64`, `2`. Reject a lossy label, invalid fields or a disagreement with the `install/slack-desc` package prefix, actual executable architecture or source identity. Version and build are filename claims until verified; a local filename provides no publisher trust.
3. **Inputs.** For a local binary bind the original validated tuple and staged bytes; require `local_origin` if unauthenticated. For a repository offer verify the selected release tree, exact relative path, package identity and detached signature as specified in [catalog evidence](09-repositories.md#void-and-slackware-verification). Preserve the validated package basename inside guest scratch for pkgtools; the host path stays opaque. Never build a `.SlackBuild` or pass scripts to a host interpreter.
4. **Prerequisites.** `installpkg` and `slackpkg` do not supply a general dependency solver. Initially support the single selected package on the pinned base only. Compare the reviewed app's runtime requirements and static ELF interpreter/library needs with the base inventory without executing the binary. Require profile evidence for additional runtime needs. Missing or unproved prerequisites → `dependency_conflict`. Block existing package/file conflicts. Do not claim a solved dependency set, guess packages from library names or perform a system upgrade.
5. **Review and install.** Show release, tuple, verification, relevant script names and digests, required base and app bytes. Record the expected payload and entry. After confirmation only, use guest `installpkg` on the exact staged file; let pkgtools handle `install/doinst.sh` in the private installer. Deny network, home and display access at this step. Unplanned package changes or damaged base files block publication.
6. **Observe.** Check the pinned release's package log (normally `/var/lib/pkgtools/packages/`, legacy `/var/log/packages/` where documented) in a fresh container. Match the complete tuple and owned file list against the staged inventory; verify the selected desktop entry and executable actually exist and belong to this package. A log or exit status alone is insufficient. Use the common image launcher and removal. Never run `douninst.sh` on the host or sweep a shared Slackware tree.

## Add a family

1. Add a requirement row including actual app use cases, fixture formats and desktop matrix; allocate one new card and test ID.
2. Register a typed family/profile with a pinned base, release support window, name/version/architecture grammar and trust policy. Add a source-definition variant and deterministic classifier before generic fallback.
3. Implement capability, metadata sync, resolve, install, observe, launch and remove. Extend validated enum/schema mappings with a forward migration only if needed. Existing receipts must remain readable.
4. Add one valid local package, repository offer, missing prerequisite, incompatible architecture, bad signature, broken dependency, interrupted apply and isolated uninstall fixture. Prove a different-family host and GTK/Qt support. Record incremental CPU, memory and disk.
5. Update the user-facing support table, [traceability](01-requirements.md#traceability), decisions and ledger. A configurable command template is not a supported adapter.
