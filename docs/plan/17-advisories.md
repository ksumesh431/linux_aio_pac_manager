# 17 · Advisories and lifecycle metadata

[Phase 2 requirements](01-requirements.md#phase-2-traceability) · [S32](work/06-updates.md#s32) · [E32](13-scenarios.md#e32) · [Update plans](16-updates.md#request-and-review-shapes)

**Proposed · R31 · S32.** Show advisory facts for this installed build and, separately, the exact update candidate: CVE, end of life, deprecation, or a specific known-bad build. An advisory identifies a risk and its authority. It supplies neither install permission nor an executable remediation.

## Feed and provenance

1. Resolve [Q13](01-requirements.md#decision-checkpoints) at S32: record the publisher, supported target coverage, authoritative vendor sources, update cadence, expiry, public verification keys and issuance/withdrawal/rotation procedure. Start with one bounded release-configured HTTPS endpoint for a normalized signed snapshot. A static file on existing publishing infrastructure suffices. Have the publisher normalize documented vendor advisories/lifecycle data and retain public source references. Don't build a general CVE crawler, parallel security scanner or inventory-upload API. At least one real release-targeted advisory and real lifecycle record must reach a clean client before verification; fixture roots prove parser behavior only.
2. Reuse [signed-document verification](09-repositories.md#signed-documents) with exact signed bytes `ASCII("aio-pac/advisories/v1") + NUL + payload`. Own roots, revision state and revocation list: a Popular or package-signing key cannot authorize advisories. Decode strict UTF-8 JSON only after signature verification; reject duplicate keys/IDs, unknown fields/schema, conflicting facts, unknown authority, invalid time/range, bad signature, count mismatch, rollback or equal-sequence mismatch. Use a maximum of 4 MiB decoded, 5,000 records, 200 coverage scopes, and 30-day validity; test each cap. A successful `304` only updates `checked_at` while the verified cache is still eligible; never extend `expires_at` or revive a revoked root.
3. `advisory_state` stores highest sequence, verified payload digest, key id, issue/expiry/check times, ETag and last error; retain the verified envelope or equivalent verifiable bytes. Publish typed coverage and record rows as one complete generation in SQLite, keeping prior valid data on failure. Cap stored generations to current plus in-progress; plans retain matched evidence/digests. An explicit, guarded `POST /advisory-refreshes` (`request_key` only) creates the coalesced `advisory_sync` operation. S33 can reuse that refresh. Render installed/advisory views from cached data only. Terminal clients use the same service.

### Data contract

The following field names are the first schema; prefer closed typed selectors and bounded indexes over a free-text rule language.

```text
AdvisoryPayloadV1 = { schema:1, sequence, issuedAt, expiresAt, count,
                      coverageCount, coverage[], entries[] }
Coverage = { id, authorityId, selector, completeKinds[] }
Entry = { id, coverageId, kind, target, status, title, reference,
          announcedAt, effectiveAt?, cveId?, fixedVersion? }
kind = cve | eol | deprecation | known_bad
status = active | withdrawn
target = build(immutable artifact pin) | interval(introduced inclusive?, fixed exclusive?)
       | stream (eol/deprecation only)
```

- `selector` names an authenticated ecosystem, authority/publisher, release/profile/ABI or verified remote, native ID, arch and branch/channel as applicable. Use a typed provider variant; no cross-provider wildcards or names. Use a release-reviewed list of authority IDs, permitted scopes and HTTPS reference origins. An advisory source key is different from a package source key. Project validated reference labels/URLs as data; opening a link requires an explicit action under [desktop link rules](11-validation.md#desktop-boundary). Escape text, reject HTML/controls and bound title/references. Scope lookup by digest; no full snapshot scan per installed row.
- CVEs require a canonical `CVE-YYYY-NNNN…` ID. Match using the provider's version order and exact native target (or an immutable build pin); a known-bad entry requires the exact build pin. Require an effective UTC date for EOL/deprecation. Before that date show scheduled lifecycle status; after it apply the policy below. An optional fixed version is only a claim from that authority for this stream. Show it as information unless the normal update service independently finds an eligible pinned offer. `withdrawn` explicitly supersedes an earlier fact at a higher verified sequence; protect last-known active applicable warnings from accidental omission, empty replacement or invalid data. Keep exact known-bad blocks until a verified withdrawal for that fact or a different candidate. Bound retained active facts under the feed caps; refuse overflow rather than dropping warnings.
- `completeKinds` is the publisher's **declared** coverage for that selector/kind within this dataset. A scoped complete empty match can be **No matching advisories in [feed]**. Missing kind, missing/mismatched authority, incomparable version, missing native identity or revoked evidence → **Unknown coverage**. Display stale last-good findings and timestamps after failure/expiry; absence of a hit or of network is never **Safe**. Validate new selectors before granting coverage. Include issue time, expiry, check time and public authority per detail.

## Exact matching

| Input | Match required |
|---|---|
| Debian vs Ubuntu or another guest | Verified distribution/profile/release/ABI and exact native package, architecture and native version order. Accept a source-package advisory for an installed binary only when authenticated metadata proves the source-to-binary and version mapping for that build. Backported packages must not inherit upstream version assumptions. |
| Portable | Verified publisher and stable index ID plus same family, arch and channel; use ordered release interval only when comparable, else exact SHA-256. A local file or source reusing a product name gets unknown coverage unless the exact build and authority can be proved. |
| Flatpak | Verified remote authority plus full app ref (arch and branch) and immutable commit; use exact commits for build/CVE findings in the first subset. Never use the host OS or an unrelated Chromium distribution's version for the match. |
| AUR / conditional Snap | AUR needs a proved mapping of the exact reviewed recipe/output and advisory authority; inherited pacman names are insufficient. For shipped Snap match authenticated system instance/snap ID/revision with confirmed authority only; no management effects. Otherwise display unknown. |

Worked checks: a Debian `clock-bin` with proved source mapping and version `1:1.2-1` in `[1:1.0-1, 1:1.3-1)` is affected, and `1:1.3-1` is outside. A namesake from Ubuntu, Flatpak or a different Debian suite is unmatched. A Flatpak stable candidate with the same display version but a different commit does not inherit an exact-commit known-bad entry. A valid snapshot with no Alpine coverage cannot clear an Alpine risk or allow automatic update.

## Decision policy

1. In `Installed/Index.tsx` and update review show separate findings for **Installed version** and **Update candidate**, including status/date, advisory ID, reason, provenance and freshness. Keep details bounded and expandable. Show unaffected scopes as such only within stated coverage. Advisories on the current build do not disable its launch/remove or mutate it. A fix for a current finding can be eligible when the new build's own evidence passes.
2. A candidate with an active verified `known_bad` finding is blocked for both manual and automatic update, including if refreshed data is unavailable but the authoritative block remains. For an active candidate CVE, effective EOL or deprecation show the warning, allow manual review with `reviewed_advisory_risk` acknowledgement bound to that plan, and block automatic application. Future dated lifecycle entries display the date and require fresh review if they become effective. Missing, unknown or stale coverage allows ordinary manual review with the gap disclosed; it does not enable automatic application. Never override package/source verification failure with an advisory acknowledgement.
3. Store an `advisory_pin` in the reviewed update: exact matched facts, coverage per kind, policy outcome digest and expiry. Recompute against current verified state and time before any provider effect. A material change clears approval and returns to review or block. Never start rechecking the feed inside a DB write transaction or wait on a nested worker. Automatic eligibility needs fresh complete coverage for the candidate's four kinds and zero blocking/manual-only findings. Keep the check about this candidate (a different app's advisory or an expired UI hint is not evidence).
4. Record `advisory_unavailable` for absent freshness/coverage where required for automation, or `candidate_known_bad` for a blocked target. Use safe localized messages, version, advisory ID and next step. Failed refresh leaves the ordinary library usable. Record only scoped source facts, counts and safe errors; no installed inventory, file paths, query or per-user identity sent upstream.
