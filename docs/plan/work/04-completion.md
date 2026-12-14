# Work cards · discovery and release

[Order](../README.md#delivery-order) · [Gate](../12-testing.md#card-gate) · [Evidence](../evidence.md#record-template)

## S18

**Popular repository directory · R17, R18 · deferred to the final card after S36 by the owner decision on 2026-12-15.** End result: one action adds a verified currently published preset; local edits remain local. The client implementation and lab fixture exist; the production publisher (owner as publisher, Option 1) is deferred with this card. Do not start this card before S36, and do not claim R18 in S23 or S36.

**Read:** [signed data](../09-repositories.md#signed-documents), [directory](../09-repositories.md#popular-directory), [Q8](../01-requirements.md#decision-checkpoints), [E18](../13-scenarios.md#e18).

1. Obtain the publisher owner, release HTTPS endpoint, public verification key and rotation procedure. Record only public identifiers and deployment references. Define the publisher-side schema/verification and independent clean-client test. Prepare signed F06 cases even if the deployment input is pending.
2. Add the `directory_state` migration, `services/directory.rs` verifier/cache, `tests/directory.rs`, `directory_sync` and request resources for refresh/add. Test duplicate IDs, wrong purpose key, invalid expiry, rollback, equal sequence with changed bytes, revoked root and 304 not extending expiry.
3. In `Repositories/Index.tsx` add Popular, freshness, eligibility, **Add**, **Edit first** and **Update available**. Recheck sequence, digest, expiry and duplicate endpoint before adding. Reuse S08 source-change state and trigger S09 sync once. Never auto-rewrite a configured source.
4. Run F07 offline/failure scenarios. Publish a real new sequence and verify against a clean client, add a supported preset with exactly one click, edit locally, republish and prove the edit remains. Record fingerprints, sequence, ETag and evidence.

**Gate:** E18, X01–X04, X06–X08, X05 impact. No hardcoded list, mock endpoint or expired list qualifies as the production round trip. Block until the real publisher is available.

## S19

**Cross-source grouping and toggle · R20 · after S17.b; S18 deferred.** End result: one app can show its verified alternatives without merging unrelated namesakes. Use manually configured sources; do not read `directory_state` or require the Popular publisher.

**Read:** [identity](../10-discovery.md#identity), [search UX](../05-experience.md#search-and-sources), [page shapes](../06-contracts.md#page-projections), [E19](../13-scenarios.md#e19).

1. Define reviewed registry mapping identities, edition, release line and automatic-eligibility flag. Include provenance and a version. Verify at least one real, user-installable application offered on two supported trusted sources before claiming the feature. Record the publisher evidence and exact editions. Add forward columns and bounded remap/rebuild where required. Write `tests/catalog_identity.rs` using verified cross-provider pairs, aliases, duplicate-looking names, custom sources and beta variants.
2. In `services/catalog.rs` group before pagination; project compact source counts with source-specific rows only when expanded. Preserve stable ordering, install associations and unavailable reasons across source changes. Realize an independent manual install action for every eligible offer.
3. Add typed `SourceDisclosure`/`OfferRow` components and `show_sources` to `Catalog/Index.tsx`. Preserve query, row, scroll and keyboard focus. Exercise exact-source drag and button to the committed provider. Avoid leaking hidden offer data or losing manual pins during refresh.

**Gate:** E19, X01/X02, X05–X08. Stop if name-only matching causes a merge or different publisher can replace the selected source.

## S20

**Fuzzy local search · R05, R19, R20, R24 · after S19.** End result: typo-tolerant, accessible navigation through a large offline catalog with measured latency and space.

**Read:** [search](../10-discovery.md#search), [ranking vectors](../10-discovery.md#ranking-specification), [budgets](../12-testing.md#budgets), [E20](../13-scenarios.md#e20).

1. Add `tests/search.rs` with exact ordering, Unicode, aliases, repeated tokens, same labels, very short queries, punctuation, misspellings, explicit filters and pagination. Build a seeded reproducible F06 100k-offer fixture without committing a huge DB.
2. Implement normalized keys, bounded matching and deterministic scoring in `services/catalog.rs` or a focused `services/search.rs`. Handle index rebuild by revision; never run a network request from search. Return one bounded page and fetch details in a bounded number of queries.
3. Implement the `CatalogQuery` route input and `SearchBox` with keyboard shortcut, IME-aware debounce, stale-response suppression, history, no-match/empty/loading states, disabled-source reasons and fallback icon. Make changes accessible via keyboard and screen reader.
4. Run the repeated search series, compare cold index cost, query p95 and extra PSS to B0. Optimize only a measured bottleneck. Re-run correctness and drift cases after an index change.

**Gate:** E20 and X01, X02, X04 offline, X05, X07, X08. No search daemon, contact per keystroke or all-catalog page payload. X06 if a projection migration is introduced.

## S21

**Current-network default selection · R20, R21 · after S20.** End result: Install chooses a defensible current candidate and manual choice always wins.

**Read:** [eligibility and measurements](../10-discovery.md#selection), [math](../10-discovery.md#deterministic-scoring), [vectors](../10-discovery.md#worked-examples-for-tests), [E21](../13-scenarios.md#e21).

1. Implement pure eligibility, cost, tie and fallback tests in `tests/selection.rs`. Include exact manual selection, missing/zero bytes, fully cached, unsigned fastest, changed source, expiry, metered network, unknown size, invalid throughput and all-offline cases.
2. Add `services/selection.rs` and a bounded transport/monotonic-clock test seam. Feed only approved origins, collect recent real samples or bounded probes, invalidate at network or source change and enforce byte/time/concurrency caps. Persist the explanatory result, not browsing history.
3. Extend the install plan input with `policy=auto` and reject mixed variants. Add default Install for approved groups, busy label, explanation, manual override and safe unavailability. Recheck the selected exact pin before apply; never silently retry using another provider.
4. Run controlled live F07 origins with reversed network conditions, apply the new winner, verify the receipt and remove. Repeat with a pinned slower manual offer. Count bytes, wall-clock, contacted origins and elapsed time. Prove source toggle and keyboard path still work.

**Gate:** E21, X01–X05, X07/X08. A ranking based on assigned provider priority, static ping or a random fallback fails the card.

## S22

**Distribution and upgrade rehearsal · R15, R16, R24 · after S21.** End result: a versioned signed candidate installed on clean supported hosts; old user state survives migrations and failure recovery.

**Read:** [packaging](../14-delivery.md#packaging), [recovery](../14-delivery.md#upgrades-and-recovery), [Q10](../01-requirements.md#decision-checkpoints), [E22](../13-scenarios.md#e22).

1. Define the supported host matrix, version and packaging owners, stable manager executable path, release channel and signing mechanism. Confirm dependency/license records, versions, build profiles, resource paths, capabilities and production launch configuration. Update `tauri.conf.json`, `build.rs`, packaging resources and release workflow only as needed.
2. Build the full distribution including `flatpak`, local assets/views and pinned profile data. Make immutable resource lookup independent of current working directory, keep all mutable writes per-user and verify the launch shortcut works without the manager window. Add clean-image jobs and documented installation instructions per supported channel.
3. Generate checksums, signature, SBOM and build provenance. Verify the artifact from a fresh host, offline shell, installed package flow, arbitrary working directory and no dev files. Confirm real OS menu links survive manager upgrade.
4. Use `tests/upgrade.rs` plus isolated VM snapshots for the oldest supported prior DB/receipt versions, corrupted copy, failed migration, interrupted work and post-backup installs. Drill rollback compatibility or forward repair. For a first release use the starter DB and a frozen prior candidate fixture, marking which was exercised.

**Gate:** E22, X01–X08 with candidate evidence. Do not publish on artifact creation. Freeze the exact artifact hashes for S23.

## S23

**Per-user release certification and handoff · R01–R26 · after S22.** End result: a reproducible release decision with user journeys, limits and ongoing support documented.

**Read:** [traceability](../01-requirements.md#traceability), [matrix](../12-testing.md#desktop-matrix), [E23](../13-scenarios.md#e23), [release procedure](../14-delivery.md#release-decision-and-support).

1. Check R01–R26 against the candidate hash, required tests and all advertised format/desktop cells, including E07.a, E17.a and E17.b. Prior evidence may be referenced only for identical artifacts and environment. Run any uncovered cross-product journeys on the frozen candidate, including a different-family host.
2. Validate pre/post state with independent oracles. Re-run the integrated network reversal, stale popular feed, interruption, offline use, performance soak, menu launch without manager, keyboard-only and restore paths. Review redacted diagnostics and retention costs.
3. Walk the release/incident runbook with another operator. Triage failures and record required remediation. A candidate code change produces a new hash and requires affected feature/regression verification plus the candidate gate. Do not dismiss a failing case by shrinking the matrix.
4. Record release notes, real compatibility table, known limits, artifact verification, pilot results, support responsibilities and go/no-go in the [release record](../14-delivery.md#release-record-template). Use only the authenticated release channel and authorized release process. Update root context to the actual decision and next maintenance action.

**Gate:** E23 and all X suites. Resolve every failed in-scope requirement or mark release blocked. Only a verified artifact with real evidence can be described as released. After verification, record the [post-S23 track choice](../README.md#phase-2) between the optional Snap scope decision and Phase 2.
