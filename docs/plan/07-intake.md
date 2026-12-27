# 07 · Intake, portable applications and Flatpak

[Native bridge](06-contracts.md#native-bridge) · [Operation protocol](04-operations.md) · [Distro adapters](08-subsystems.md) · [Limits](11-validation.md#limits)

## Intake

The entry point takes a native selection and a `Drop` or `Picker` origin. A catalog download starts from a verified offer and joins at the private staged-file boundary. No arbitrary URL, local path, destination or executable is accepted from page code.

Phase 2 [terminal file commands](18-cli.md#command-map) and [file-manager Open With](19-open-with.md#native-activation-and-intake) join the same native handle/staging path. All origin modes use the same classifier and explicit review. [File replacement](16-updates.md#manual-file-replacements) also needs an explicit, owned installation target.

1. Verify the desktop is ready and the initiating window is `main`. Apply the batch count and queue limits before opening files. Allocate a batch ID and one operation key per item; keep each item's safe basename and outcome. A cancelled picker creates no item. An empty/oversized batch yields a clear intake error.
2. Move the selection to a bounded native task. Accept absolute local regular files only, including readable portal-granted files. Reject ambiguous lossy path conversions, unsupported URIs, directories, devices, pipes and links. Open without following the final link or blocking on special files, then check metadata on the opened handle. A portal permission may disappear quickly: retain the handle immediately, not a path to reopen later.
3. Keep `operationKey → owned handle` in a bounded in-process map until the worker takes it. Reserve the handle before waking the worker. On DB failure close it and remove the entry. A restart loses unconsumed handles; ask for re-selection if verified staging never completed. Never log parent directories.
4. In `planning`, stream the opened file to `D/staging/<operationKey>/input.part` using a bounded buffer, count actual bytes, check cancellation, free space and maximums, and compute SHA-256. Compare observed length and identity before and after copying, flush/sync, rename to `input` and journal `staged`. Never mark the original executable, move it, or use it as a mutable source at commit.
5. Detect the format from content with bounded parsers. Record declared extension, detected family, architecture, identity, trust, entry options and expected bytes. If an extension indicates a specific other supported package, fail `format_mismatch`. Generic tar suffixes can contain more specific package types. A missing suffix may be accepted only with unambiguous supported content.
6. Resolve a provider. If it has not landed or a prerequisite is missing, show **Recognized, provider unavailable**. S04 may end here. An unknown or malformed type is distinct from missing provider support. Persist no executable actions derived from a filename.
7. An identical digest in the same batch is reported as a duplicate of the first item, not silently discarded. Across operations, use the slot and idempotency rules. Recheck staged digest, provider identity, availability and constraints before apply. On cancel or expiry, remove only private scratch belonging to this operation.

### Classification order

| Priority | Positive identification | Failure decision |
|---|---|---|
| 1 | Flatpak bundle recognized by the native reader; `.flatpakref` or `.flatpakrepo` parsed as a bounded key file with exactly the correct section and typed fields | Descriptor can route to source review; never treat an arbitrary key file as a command. |
| 2 | ELF family with AppImage marker at offset 8, valid compatible ELF header and corresponding filesystem layout | Ordinary ELF is unsupported; bad marker/layout is not a portable executable fallback. |
| 3 | Debian ar with `debian-binary`, control and data members; binary RPM with native header and payload identity | Source RPMs, corrupt members and incompatible architecture are rejected. |
| 4 | [Snap, S25](15-snap.md#local-intake): standalone SquashFS containing a valid `meta/snap.yaml` | A SquashFS signature alone is insufficient. An assertion is verification material, never an app. |
| 5 | Alpine package verified as such by compatible `apk-tools` (including older multi-member format where supported) | Android ZIP/APK and unrelated gzip streams are not Alpine packages. |
| 6 | Bounded tar scan finds Arch `.PKGINFO` and matching pacman metadata, or one AUR package base containing both `.SRCINFO` and `PKGBUILD`; S07.a adds the [XBPS and Slackware rules](#archive-dispatch) | Package-specific metadata reserves its family. Conflicting types, incomplete recipe or missing required fields fail closed. |
| 7 | Generic prebuilt tar application matching the portable rules below | Reject source trees, ambiguous unsupported layouts and non-app archives. |

Use the file descriptor's bytes, never filename-only MIME detection. A missing reader must not demote a known package to generic tar. Do not rely on external `file` output or localized human-readable CLI text as a protocol.

### Archive dispatch

**S07.a · [fixtures](12-testing.md#fixtures) F02/F09 · [E07.a](13-scenarios.md#e07a).** This follows the S07 portable lifecycle. `.tgz` means gzip-compressed tar; `.txz` means xz-compressed tar. Both can carry a portable app or a Slackware package. A Void `.xbps` can also look like a compressed tar stream.

1. Select the decoder from the staged bytes. Scan effective names and bounded metadata through the end of the archive under [file limits](11-validation.md#limits), even after finding `AppRun` or a package marker. Normalize leading `./` and PAX/GNU overrides. Check package roots **before** stripping a portable wrapper. A wrapped reserved layout is unsupported unless its own format permits it (e.g. AUR). No extraction or invocation of any package tool in this scan.
2. Collect all family signals. Do not pick the first match. Reserve the archive as soon as a family-specific marker appears. One complete family goes to that provider; multiple families, repeated metadata, a partial pair, corrupt metadata or a failed scan never become portable. Preserve Alpine, pacman and AUR precedence. Honor path, count, size, expansion and cancellation failures distinctly.
3. Apply the rows below to drops, picker bytes and later downloads. A specific filename or catalog provider contradicting content is `format_mismatch`; an unsupported layout or decoder is `unsupported_format`. Missing support for an otherwise recognized family is `provider_unavailable`. Never offer **Try as tar**.

| Observed data, regardless of entry order | Decision |
|---|---|
| Root `props.plist` and `files.plist`, both regular files, with XBPS `pkgver`, `architecture` and file metadata | Reserve `xbps`. Require a matching native read at [S17.a](08-subsystems.md#void-xbps). Either marker alone, a non-XBPS `.xbps`, or malformed fields stop intake. |
| Root `install/slack-desc`, payload under a system prefix such as `usr/` or `opt/`, and a `name-version-arch-build` basename whose name matches the description prefix | Reserve `slackware` for [S17.b](08-subsystems.md#slackware). `install/doinst.sh` and `install/douninst.sh` are optional package signals, never entry points. An orphan hook, missing description or conflicting identity blocks this subset. |
| A package-style Slackware basename and system tree but insufficient metadata; or a SlackBuild recipe tree | Ambiguous or source-only: reject. A filename alone cannot authorize pkgtools, and an executable in the tree cannot authorize the portable path. |
| No reserved signals, valid `Clock.tgz` / `Clock.txz` portable tree | Use [S07](#tar-applications) with the same inventory, selection, receipt and removal rules as `.tar.gz` / `.tar.xz`. Compression must agree with the declared alias. |

**Revalidation.** Carry the staged SHA-256, detected family and decoder into review. Recheck before apply. If two names refer to identical portable bytes they share the existing slot. Keep previously installed copies on their recorded provider; reclassify only new inputs and uncommitted plans. At S09 also reject a signed `tar` offer containing a reserved package.

## Shared provider contract

Each provider implements the following behaviors in its module. Reuse the same plan, journal, verification, publication and cleanup actions. No provider directly updates React state or constructs its own route.

| Phase | Required output / constraint |
|---|---|
| Capability | Scope, available versions, architecture, missing runtime and actionable reason. Probe lazily; no automatic dependency installation. |
| Inspect / resolve | Typed identity and choices; expected before-state; downloads, permission changes, base and dependency costs; complete reviewed plan. Never run the dropped code. |
| Apply | Accept only the private, revalidated plan and content. Label created resources with the operation/installation where supported. Capture the actual provider locator. |
| Observe | Independently produce `Absent`, `Exact`, `Different` or `Unknown`. Nonzero command, timeout or unavailable runtime is not evidence of absence. |
| Launch | Resolve the verified installed locator only. No network lookup or fallback to another version. Report startup failures. |
| Remove | Verify owner and exact current identity; remove only this copy. Re-observe absence. Preserve data, runtimes and unrelated objects. |
| Recover | Distinguish missing projections from missing provider work. Use the [restart matrix](04-operations.md#restart-reconciliation). |

## AppImage

**S05 · `src/services/packages/appimage.rs` · [specification](https://github.com/AppImage/AppImageSpec/blob/master/draft.md)**

- Parse ELF magic, class, endianness, machine and bounded offsets; verify `41 49 02` at byte 8 and a plausible Type 2 SquashFS layout using a reviewed read-only parser. `41 49 01` and ISO layout identify a supported Type 1 candidate. Legacy Type 1 markers are not universal; do not classify ordinary ELF as Type 1. State exactly which variants passed. Check execution support, mount policy and FUSE/runtime conditions separately.
- Never invoke the file, including self-extraction, version or help switches, to inspect it. Read optional desktop metadata and icon as untrusted bytes under limits; ignore external `Exec` and unknown actions. A valid image without usable metadata gets a display label and generic icon; do not invent publisher/version claims.
- Copy to `entry/payload/app.AppImage`, compare the original staged digest, then set owner-only executable permission on the **installed copy** after confirmation. Store the inventory, generate `launch.desktop`, and publish using I1–I6. An installed AppImage is a native user program, not a sandbox; state that in a local manual review.
- On Open, verify the regular executable and digest, use direct process arguments and an ordinary user environment filtered of manager secrets. A missing compatible runtime is a clear provider error. Do not automatically extract-and-run alternative code. An inability to launch a known test app fails the card even if copying worked.
- Removal checks the owned file digest and private tree, then withdraws the launcher and removes only the copy. Test a copied file with no initial executable bit, paths with spaces, a duplicate, an in-use app, changed payload, missing FUSE, and real Type 2 and claimed Type 1 samples.

## Tar applications

**S07 · `src/services/packages/archive.rs`**

1. Select a streaming decoder by content. Accept plain tar, gzip, xz, zstd and bzip2 with the documented extensions. Enforce both compressed and expanded limits during actual reads. Never rely solely on a claimed size. Do not recursively extract nested archives.
2. Parse final effective names including PAX/GNU long-name fields. Normalize a leading `./`, optionally strip **one** common wrapper directory, and reject empty, absolute, escaping, duplicate, ambiguous or colliding names. Apply the same normalization when writing as when inspecting. Reject non-regular/non-directory entries, links, devices, sparse entries and special permission bits in the first implementation. Do not copy archive ownership, ACLs or extra capabilities.
3. Collect a bounded inventory: relative path, kind, length, sanitized mode and digest. Enforce per-entry, total, path and nesting limits. An extraction that differs from preview, contains newly discovered entries or ends early fails before publication. Operate relative to a fresh private root with no-follow/exclusive creation; never invoke an archive-supplied installer.
4. Choose among compatible executable ELF entries with the archive's executable intent. Prefer a unique recognized `AppRun` binary, then a single validated packaged desktop mapping to a contained binary, then a unique top-level or `bin/` executable. Multiple plausible candidates require labeled `choice_id` options. No arbitrary typed path. A source-only archive, script-only installer, library-only tree or no valid entry produces `no_entrypoint`.
5. Preserve the necessary application-relative layout in `entry/payload/`; directories private, data non-executable, only validated runtime executables executable. Use the contained entry's declared safe working directory. Hash and persist the complete inventory, publish atomically, and use a fallback icon on metadata failure.
6. On launch and removal, verify the inventory and reject unexpected substitutions. Never delete newly created documents found inside the tree. Explain manual resolution for applications that write alongside their own binaries. Test both a single wrapped tree and a multi-candidate tree, every claimed compression, path attacks, truncation, excess expansion, a changed entry and a source archive.

## Flatpak

**S10 · `src/services/packages/flatpak.rs` · [user/ref semantics](https://docs.flatpak.org/en/latest/using-flatpak.html) · [native API](https://docs.flatpak.org/en/latest/libflatpak-api-reference.html)**

### Capability and evidence first

- Prove a system `libflatpak` Rust binding with the pinned GTK/GLib dependency graph in a minimal test. Use a feature named `flatpak` for this adapter; include it in full CI and distributed builds, declare the native shared-library dependency and test clean installs. A stripped developer build reports unavailable. Do not assume a build linked to a missing shared library can start.
- Keep GLib objects on a suitable worker thread/context, marshal progress as owned data and honor cancellation boundaries. Confirm actual installed binding symbols and signal behavior, particularly preview, remote creation and authentication. Pin the compatible version in the lockfile. If resolution itself changes remotes, use a disposable planning installation for that part and compare the final transaction to the approved facts before proceeding.

### Planning by input

| Input | Procedure |
|---|---|
| User remote offer | Resolve exact remote and `app/<id>/<arch>/<branch>` in the **user** installation. Read commit, runtime, download delta, related refs and permissions. Ignore runtime-only results in Discover. |
| `.flatpak` | Use a native bundle reader such as `FlatpakBundleRef` on staged data. Obtain ref, metadata, origin, sizes and optional icon. Show whether signature verification is available. Do not import a new remote or runtime source during preview. |
| `.flatpakref` | Parse a bounded reference, validate URI, ID, branch, key and runtime repository. Match a known trusted remote or start a separate source review. Resume with a fresh plan after the source exists. No silent key or remote add. |
| `.flatpakrepo` | Parse as a source definition, not an app. Normalize endpoint, key material and target, then use [repository review](09-repositories.md#mutations). |

### Apply, observe and remove

1. Take a baseline of existing user refs and affected remotes. If the exact app ref already exists outside the registry, show **Managed elsewhere**. Detect same app on another branch and its desktop export implications. Do not change the current branch of an unrelated installation without a supported explicit plan.
2. Build a `FlatpakTransaction` for user scope; use the API appropriate to the reviewed ref or bundle. Collect resolved operations before committing. The upstream `ready` signal exposes the resolved set and can stop continuation. Verify the chosen binding's behavior with test remotes; disallow unexpected remote additions, removals, unrelated updates or a changed commit. Exclude unsupported authenticated flows with an actionable reason.
3. At confirmation reconstruct the transaction; allow continuation only for the approved operation set. Check runtime/extension commitments too. Reject invalid signatures, preserve the library on cancellation and re-observe after any partial error. Capture which resources were pre-existing. A newly added runtime is not blanket ownership for deletion.
4. Verify exact user ref, origin and commit through the installation, record the locator, and inspect the normal exported desktop entry. Keep the common private launch entry and avoid a second menu item. Launch the exact scope/ref with the native library or its documented unambiguous user-scoped launch command, pinned in the adapter contract.
5. For removal verify the matching current commit/origin and absence of running instances. Construct a transaction removing precisely that app ref and the extensions that belong to it (`<app id>.…`, such as `.Locale`), which Flatpak removes with the app; reject any other operation. No global cleanup, user-data deletion, dependency sweep or system operations. Verify the user ref is gone and existing other branch/system fixtures remain. If externally updated, preserve the app and report drift for explicit reconciliation.

### Integration fixtures

Use an isolated VM user with a signed fixture remote, small GTK/Qt app refs, one shared runtime, a second branch, a same-name external installation, a bundle and two references (known remote, new remote). Compare the user and system inventory and remote lists before preview, after cancel, after commit, and after remove. Test offline cached metadata, missing runtime, changed commit, bad signature and stopped transaction. Repeat the file paths with both desktop file managers.
