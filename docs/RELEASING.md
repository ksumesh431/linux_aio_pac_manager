# Releasing AIO PAC Manager

This is the operational guide for the production release. It covers the GitHub
environment, signing key, tag procedure and verification. The release decision
and evidence remain in [the plan](plan/14-delivery.md#release-record-template)
and [the ledger](plan/evidence.md).

## At a glance

| Item | Value |
|---|---|
| Channel | GitHub Releases on `github.com/ksumesh431/linux_aio_pac_manager` |
| Workflow | `.github/workflows/release.yml`, triggered only by tags matching `v*` |
| Environment | `release` with required reviewer `ksumesh431` and tag rule `v*` |
| Signing | CI-only, Ed25519 production key |
| Public key | `packaging/release-public.asc` |
| Fingerprint | `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891` |
| Expiry | 2105-11-26 (79 years; the longest finite GPG expiry) |
| Owner files | `~/aio-release-key/` (outside the repository) |

## One-time GitHub setup

1. **Create the environment.** Repository **Settings → Environments → New
   environment**, name it exactly **`release`**.
2. **Protect it.** Add **Required reviewers** (`ksumesh431`) and a deployment
   rule **Tag → `v*`**. This makes the signing and publishing jobs wait for
   approval and blocks non-tag deployments.
3. **Add environment secrets** (not repository secrets):

   | Secret | Value |
   |---|---|
   | `RELEASE_GPG_PRIVATE_KEY` | contents of `~/aio-release-key/private-key.asc` |
   | `RELEASE_GPG_PASSPHRASE` | contents of `~/aio-release-key/passphrase.txt` |
   | `RELEASE_GPG_KEY_ID` | contents of `~/aio-release-key/fingerprint.txt` |

   The private key is multiline; paste the whole armored block. Do not add these
   as repository secrets: repository secrets are visible to every workflow,
   while environment secrets are limited to jobs that use the protected
   `release` environment.
4. **Publish the public key.** `packaging/release-public.asc` is committed. Keep
   the fingerprint in the README/release notes.
5. **Protect the refs.** Protect `main` and release tags; only the tag-triggered
   workflow can sign.

The owner confirmed on 2026-12-15 that the three environment secrets were added.
The first production workflow run (`50160055066`) published `v0.1.0` on 2026-12-17/18.
Note: when checked during that release, the `release` environment's **Required reviewers** checkbox was unchecked; enable it before future releases.
The owner postponed this until the project is almost complete ([D50](plan/02-architecture.md#decision-record)). Until then the signing and publishing jobs start by themselves, so push a tag only after hosted CI on `main` is green.

## The key directory

Everything lives outside the repository in `~/aio-release-key/` (mode 700; files
mode 600):

```text
private-key.asc       -> RELEASE_GPG_PRIVATE_KEY
passphrase.txt        -> RELEASE_GPG_PASSPHRASE
fingerprint.txt       -> RELEASE_GPG_KEY_ID
public-key.asc        -> copied to packaging/release-public.asc
revocation-cert.asc   -> keep offline, never upload
README.txt            -> setup, backup and rotation notes
generate-release-key.sh
```

Back up the directory to encrypted offline media. Losing the private key means
the key cannot sign again; losing the revocation certificate makes a compromise
harder to revoke. Never commit this directory or paste its secrets into an issue,
chat or log.

## Release procedure

1. **Freeze the source.** Update the version in `Cargo.toml`, `Cargo.lock` and
   `tauri.conf.json`; commit on `main` with a clean tree.
2. **Run the local gate.** `cargo fmt --check`, default and `--features flatpak`
   clippy, `cargo test --locked`, the Flatpak test, `npm run types:check`,
   `npm run check`, `npm run build`, and the release build.
3. **Tag and push.**

   ```sh
   git tag -a v0.1.0 -m "AIO PAC Manager 0.1.0"
   git push origin v0.1.0
   ```

4. **Approve the deployment.** The workflow runs `verify`, `package`, `sign` and
   `publish`. The `sign` and `publish` jobs wait for the `release` environment
   reviewer. Approve only after the verify/package jobs pass.
5. **Verify the published release.** Download the assets and check:

   ```sh
   gpg --import release-public.asc
   gpg --verify SHA256SUMS.asc SHA256SUMS
   sha256sum -c SHA256SUMS
   gpg --verify aio-pac-manager_0.1.0-1_amd64.deb.asc aio-pac-manager_0.1.0-1_amd64.deb
   ```

6. **Publish the notes.** The release includes `RELEASE-NOTES.md`, the SBOM,
   provenance, checksums, public key and detached signatures. Record the release
   decision and pilot result in the ledger.

## What the workflow does

| Job | What it does |
|---|---|
| `verify` | Format, clippy, tests, Flatpak test, frontend typecheck/lint/build |
| `package` | Builds the release binary and assets, stages the root, builds the `.deb`, Fedora RPM and Arch package from pinned base images |
| `sign` | Imports the environment key, signs every artifact and `SHA256SUMS`, verifies all signatures |
| `publish` | Creates the GitHub Release and uploads the packages, SBOM, provenance, notes, checksums, public key and signatures |

The workflow does not run on pull requests or branches. A manual dispatch was
deliberately removed so the only path is a version tag.

## Rotation and expiry

The key expires on **2105-11-26**, the longest finite expiry GnuPG accepts.
`0` would mean “never expires”. Do not use 80 years or more: the 32-bit OpenPGP
timestamp overflows and GPG sets the expiry to the creation date, which makes the
key effectively already expired.

To extend the existing key:

```sh
gpg --homedir ~/aio-release-key/gnupg --batch --yes \
  --pinentry-mode loopback --passphrase-file ~/aio-release-key/passphrase.txt \
  --quick-set-expire EF85C147DAE8E2DC0E176BE838BC4D7ED5716891 79y
```

Then re-export `private-key.asc` and `public-key.asc`, update
`packaging/release-public.asc`, and publish the updated public key in a signed
release.

To rotate:

1. Generate a new key in a new directory with `generate-release-key.sh`.
2. Publish the new public key in a signed release before switching.
3. Accept both keys during the documented overlap.
4. Revoke the old key if it is compromised, and never replace an artifact hash
   under an existing release.

## Troubleshooting

- **Workflow did not run:** the tag must match `v*`; push the tag, not only the
  commit. Check the environment tag rule.
- **Signing failed:** check the three secret names, that the private key is
  multiline and complete, the passphrase matches, and `RELEASE_GPG_KEY_ID` is the
  full 40-character fingerprint.
- **Environment approval is pending:** open the workflow run and approve the
  `release` deployment.
- **`gh release create` asset error:** the publish list is explicit; a duplicate
  or missing file usually means the package names changed.
- **Key expired:** extend it with the command above, re-export the public key and
  publish it before the next release.

## Security

CI signing decrypts the private key inside the GitHub runner. The protected
environment, required reviewer, tag-only trigger, protected refs and minimal
permissions are what keep that acceptable. For stronger custody, sign offline on
a trusted machine and upload the signed files to the same GitHub Release. Never
describe CI signing as hardware-backed custody.
