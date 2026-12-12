# 11 · Validation, trust and error handling

[Interface](06-contracts.md) · [Provider contracts](07-intake.md#shared-provider-contract) · [Tests](12-testing.md)

## Validation order

Treat a dropped file, application metadata, source definition, signed feed, provider output and persisted receipt as data requiring validation. Even correctly signed content can be incompatible or oversized. Use the cheapest rejecting check first. Test each row with a valid case, its boundary and one failed case, verifying **absence of subsequent effects**.

| Stage | Checks | Reject before |
|---|---|---|
| V01 · transport | Existing loopback guard, same-origin web middleware, CSRF, desktop handle, correct native window, readiness and scoped key | Native I/O, opening a dialog or starting work |
| V02 · shape | Size, required fields, closed enums, mutually exclusive union fields, canonical IDs, ranges, typed query constraints, supported schema | Query construction or policy evaluation |
| V03 · ownership | Resolve current OS-user resource, revision, `managed`, slot, exact source generation, request digest and deduplication | Changing a previously reviewed object |
| V04 · intake | Absolute local regular file, bounded count, actual opened metadata, readable portal grant, private copying, hash and re-stat | Unpacking or interpreting package content |
| V05 · content | Content-based classification, archive containment, signature/provenance, manifest, architecture, ABI, size and dependency feasibility | Installation planning that assumes trust |
| V06 · source | Supported profile, HTTPS, allowed purpose/origin, key fingerprint, native verification path, recency, monotonic sequence | Storing an enabled source, changing eligible offers or downloading unverified inputs |
| V07 · intent | Explicit user action, valid unexpired plan, all required acknowledgements, exact hashed plan and choices | Any provider mutation |
| V08 · preflight | Current source/solver pins, unchanged staged bytes, owned roots, disk, locks, running-state and runtime prerequisites | Each irreversible step |
| V09 · observation | Expected provider identity or confirmed absence, receipt and export integrity, registry and filesystem postconditions | Marking success or deleting evidence |
| V10 · output | Safe text, length caps, redaction, user-facing translation, recovery action and audit correlation | Rendering provider or filesystem details |

## Limits

Proposed starting policy for a desktop workload. Keep numbers in one typed Rust policy module (expose only necessary input hints) and test just inside, exactly at and just outside. Revisit with measured packages and record decisions; never silently truncate package content, checksums or a dependency list.

| Boundary | Default limit and response |
|---|---|
| IDs and timestamps | `key`: exactly 32 lower-hex chars. `hash`: 64. Revision/sequence positive safe integer. Slug 1–64 ASCII alphanumeric including internal `-` or `_`, starts alphanumeric. Server, not client, supplies timestamps. |
| Request | 64 KiB ordinary form, at most 8 nested levels and 128 fields. Cap native dialog concurrency at 1 per window. No binary upload through these forms. |
| Query and list | 128 Unicode scalars, ≤8 tokens, default page size 30, max 50, checked page arithmetic, `show_sources` is `0` or `1`. Invalid optional filters may fall back per framework; never turn malformed exact selection into auto. |
| Display | Label 1–96 scalars, package title ≤160, summary ≤500, error message ≤400; reject controls, NUL and misleading direction controls. Long native paths can be abbreviated for display only. |
| Native identifiers | Per-provider grammar and length (default 1–255 bytes), version 1–256 bytes, enum profile/arch. Reject leading option markers, newlines, wildcard expansion and option-shaped names. Keep valid native qualifiers such as epoch and release only in typed fields. |
| URL and verification data | HTTPS URL ≤2,048 bytes, bounded relative paths, no user info. Public key data ≤16 KiB per definition, max 4 scoped keys. Verify scheme and fingerprint exactly, not a short suffix. |
| File intake | ≤8 files in one drop/picker batch and ≤16 uncommitted intake items. 4 GiB per input, 8 GiB staged inputs per batch, stream in ≤1 MiB chunks. Refuse space overcommit before copying another item. |
| Tar / portable tree | ≤100,000 entries, depth ≤32, component ≤255 bytes, normalized relative path ≤1,024 bytes, ≤8 GiB expanded, ≤100:1 expansion. Apply to actual decoded bytes, entry count and metadata, not just headers. No links or special entries. |
| Metadata | Per package descriptive record ≤64 KiB; descriptor ≤256 KiB; ≤512 KiB for one recipe text file, ≤4 MiB total reviewable recipe content, ≤16 reviewed AUR package bases, no cycles. Large non-recipe sources use verified separate downloads. |
| Package markers | Apply descriptor limits to XBPS properties and Snap YAML, descriptive limits to `slack-desc`. Stream file manifests under the archive entry/byte limits. No external XML entities, YAML expansion, mounts or script evaluation. Bound a Snap assertion bundle to 1 MiB, 32 assertions and 256 KiB per assertion. |
| Directory / catalog | Directory decoded payload ≤1 MiB and ≤500 entries. Signed portable index ≤16 MiB decoded. Native source sync ≤256 MiB decoded metadata and ≤250,000 candidates per source, streamed in chunks; larger sources need a validated app-only projection or a recorded new budget. Preserve previous generation on overflow. |
| Icons | ≤1 MiB per input file, ≤1,024×1,024 and ≤1,048,576 decoded pixels. Re-encode raster to ≤96×96 PNG. One failure means fallback glyph. |
| Network | ≤3 validated HTTPS redirects, 5 s connect, 15 s no progress for metadata, 60 s metadata request total. Artifact transfers: 60 s no progress, 30 min total; validate signed size with a configured ceiling. Selection uses the much smaller [probe limits](10-discovery.md#measuring). |
| Provider work | Probe ≤5 s, resolve ≤2 min, catalog sync ≤10 min, guest install ≤30 min, reviewed build ≤60 min. Cap guest CPU, memory, processes, disk and output based on the tested profile. Separate long-lived app launches from operation deadlines. |
| Feedback | Coalesce progress to ≤4 Hz, visible active polling at 1 Hz, no idle poll. Review timeout 15 min. Private uncommitted staged input lifetime ≤24 h; delete earlier on safe completion or expiry. Never expire unresolved evidence. |

**Storage preflight:** on each filesystem independently reserve staged copy + worst-case extraction + planned new layer/runtime bytes + temporary duplication + `max(256 MiB, 10% of estimated new bytes)` headroom. Do not count already downloaded verified content twice. Treat unknowns as explicit unknowns; use a bounded upper estimate or refuse if safe capacity cannot be established. Recheck while streaming. `ENOSPC` leaves live library and original input intact.

## Trust policy

| Class | Examples | Manual / automatic policy |
|---|---|---|
| `verified` | Authenticated package/index chain from a reviewed publisher, expected architecture and exact pin | May install manually. Auto only with independently reviewed equivalence, supported target and remaining [eligibility conditions](10-discovery.md#eligibility-before-measurement). |
| `custom` | Valid custom key/endpoint with working native verification; no reviewed equivalence | Show source and fingerprint. Manual specific offer only. A popular preset does not automatically make every downstream binary equivalent. |
| `local` | Valid file supplied by user without authenticated origin where the format/provider permits it | Show **Publisher not verified** and `local_origin` acknowledgement. Manual local decision only; never bypass an actual signature failure or native mandatory trust policy. |
| `recipe` | AUR recipe with pinned content and required source validation | Review all build inputs and `reviewed_recipe` acknowledgement; never auto-select. |
| `blocked` | Invalid signature, revoked root, changed pin, unsupported format, wrong architecture, unsafe contents or unsatisfied policy | Show reason; no override, launch or fallback. A known bad signature cannot be relabeled as unsigned local content. |

Signature evidence, artifact hash, identity matching and explicit consent solve distinct problems. A SHA-256 computed after a local drop detects subsequent change, not publisher authenticity. A trusted publisher cannot grant its application permission to change the manager's own configuration.

- **S07.a, S17.a, S17.b:** reserve [package metadata](07-intake.md#archive-dispatch) before portable extraction. Missing readers cannot demote a package. Local XBPS/Slackware inputs without authenticated origin are manual only. An invalid native signature or a failed [snapshot check](09-repositories.md#void-and-slackware-verification) is `verification_failed`. Re-indexing or renaming cannot downgrade the failed proof to `local`.
- **S25–S26 only:** [Q11](15-snap.md#scope-gate) and demonstrated OS authorization are prerequisites for system effects. Valid assertions are mandatory even for local snaps. `system_snap` records user intent, never supplies OS permission. Do not send daemon credentials, assertion bundles, raw responses, snapshot contents or other users' details to the page or logs. No system service access from browser preview.

## Desktop boundary

- Preserve the vendored loopback transport guard, session and CSRF middleware. Require the actual injected desktop runtime for effects. Limit capabilities to `main` and the minimal needed core permissions. Avoid shell or filesystem privileges in the WebView. A server request cannot grant itself a native capability.
- Remove external font loads and use a tested **HTTP response** CSP for the loopback root: self-only scripts/modules and connections, no object or frame embedding, local images, bounded style policy for the actual rendered layout. Account for framework-generated inline markup with narrow nonces/hashes where necessary. Verify emitted headers and loaded assets in the release WebView rather than assuming a `tauri.conf.json` setting covers external HTTP content.
- Keep packaged navigation on the authenticated application origin, reject unintended new windows, and exclude development URL/devtools overrides from release behavior. Use a supported Tauri hook/plugin scoped to the main window if needed. Native documentation links, if implemented, open in the system browser only after validation. No arbitrary opener route.
- Never pass raw filenames, package metadata or scripts into WebView evaluation. Use only the fixed [event bridge](06-contracts.md#native-bridge). Escape untrusted text. Do not render HTML descriptions, SVG payloads, inline event handlers or arbitrary remote images.

## Filesystem boundary

- Validate local input with an opened handle. Stage to private owned roots outside web-accessible storage. Preserve original bytes and modes. Use directory-relative operations with no-follow checks for every component and exclusive creation for new destinations. Confirm directory ownership and type after opening. A simple `starts_with(root)` string test is insufficient.
- Reject escape through absolute or parent components, symlinks, hard links, archive metadata overrides, devices, sockets, unsafe modes, invalid encoding and duplicate normalized paths. Re-test after stripping a common archive root. Do not follow a changed parent between checking and writing.
- A provider locator is data, not a filesystem deletion target. Only known relative inventory entries under an opened owned root, exact verified exports or specific labeled provider resources may be removed. Compare external export names and digests. Unknown user-created files are preserved and reported.
- Cache eviction has its own namespace and respects in-use pins. Garbage collection never sweeps `apps/`, Flatpak storage, OCI storage, a home directory, an entire OS cache or unknown staged trees. Reconciliation inventories what exists first.

## Network boundary

- Restrict outbound calls to compiled release endpoints and explicitly configured, validated source origins for their declared purpose. Require trusted TLS, validate the canonical destination, DNS resolution, actual connection and every redirect. Default production sources are public HTTPS; block local/private/reserved destinations and unintended proxy redirects. A future intranet repository feature needs a distinct scoped policy. Test origins use an injected, test-only client/isolated VM, never a production bypass flag.
- Join only verified relative paths; any CDN/mirror must be explicitly covered by the source policy and native trust chain. Apply equivalent constraints to guest tools by generating fixed source endpoints, limiting egress to the resolved source set and testing the guest path. If the relevant runtime cannot enforce a required constraint, do not advertise it as supported.
- Use timeouts, bounded decompression, conditional validators, rate-limit handling and cooperative cancellation. Never send the desktop application's cookies, launch data, selected file paths, search text or environment secrets upstream. No hidden network access to classify an ordinary local file. Resolve dependencies only when the UI makes the network need clear.
- The signed directory and package artifacts have separate trust chains. Store scheme, full fingerprint, pin and verification timestamp in private provenance. A failed verification invalidates the candidate, not the prior verified cache. Disabled or revoked sources cannot provide new auto-installs.

## Process boundary

`src/services/runner.rs` owns short-lived tool supervision. The input is a typed action enum plus verified data. Resolve the executable from a known program registry, construct an explicit vector of arguments and use a controlled working directory. The normal UI never provides an executable, options, shell fragment, guest config or arbitrary environment variables.

1. Start with the framework's array-argument process API and `process::fake()` where output is small. Confirm actual timeout, environment clearing and memory behavior in the installed `processes.md`. For streaming/subprocess-tree control that cannot be bounded there, isolate a narrowly scoped supervised process implementation behind the same typed runner. Enable only required direct Cargo features.
2. Explicitly whitelist required environment for a probe, resolver, installer, builder or launch. Force deterministic parsing locale where appropriate; user app launches keep the user's locale. No inherited app secrets. No host administrator commands, interactive password collection, shell evaluation or accepting output as another command.
3. Drain both stdout and stderr concurrently. Parse structured or explicitly versioned machine formats; don't infer success from English text. Bound retained diagnostic tails to 16 KiB per stream before redaction. Cap structured output separately and reject incomplete records. Map a spawn failure, nonzero exit, timeout and failed observation to different domain failures.
4. Journal created identities before releasing ownership. Cancel only safe phases; do not mistakenly assume killing a client undoes work already submitted to a provider. At deadline re-observe the durable state before releasing a slot. Reap owned children. Never stop another user's or unrelated process.

## Failure catalog

Use one stable string code from a typed failure enum plus an optional safe field and suggested next action. The mapping below applies across providers. An uncertain effect always overrides a normal failure outcome with `needs_repair`.

| Code(s) | Outcome and operator-visible action |
|---|---|
| `desktop_required`, `not_ready`, `already_open` | No action. Open the installed desktop app, wait for recovery or return to the existing window. |
| `invalid_input`, `invalid_choice`, `request_conflict` | Reject before enqueue or re-render current choice. Keep safe input; no new effect. |
| `busy`, `source_busy`, `in_use` | Wait for current operation or ask user to close the app. No forced takeover. |
| `input_expired`, `file_changed`, `file_unreadable` | Discard untrusted staging and reselect. Never reopen an old path automatically. |
| `unsupported_format`, `format_mismatch`, `unsafe_archive`, `no_entrypoint`, `limit_exceeded` | Stop, explain supported file/limit and preserve original. |
| `provider_unavailable`, `incompatible_target`, `dependency_conflict` | Explain missing runtime, architecture, unavailable release or dependency. Offer only valid targets. |
| `insufficient_space`, `storage_failed` | Stop new writes, preserve live data. Show capacity needed/available if known. |
| `not_owned`, `already_installed`, `already_removed` | No new change. Show the actual status or link to the owned copy. |
| `source_invalid`, `source_duplicate`, `source_changed`, `source_in_use` | Highlight field, existing source, diff or disable option as appropriate. |
| `verification_failed`, `directory_expired`, `directory_replay`, `trust_revoked` | Keep last-good data, block new affected changes and offer verified refresh. |
| `offline`, `network_timeout`, `rate_limited`, `comparison_unavailable` | Preserve work, explain retry timing or offer manual selection. No silent substitution. |
| `plan_expired`, `plan_changed`, `stale_revision` | Replan or show current state. Clear prior confirmation. |
| `build_failed`, `provider_failed`, `provider_timeout` | Show safe stage and operation reference. Confirm effect state before retry. |
| `identity_drift`, `export_conflict`, `observation_unknown`, `recovery_required` | Preserve evidence. Recheck, repair only proved projections, or use recovery procedure. |
| `internal_error` | Correlation ID and safe next step. Report locally; do not expose raw exception text. |

## Data handling and observability

Record `operationKey`, phase, previous/next state, provider kind, profile ID, duration, byte counts, outcome, retry count and failure code. Correlate native, handler and worker events with this key. No telemetry by default. A log line is not a substitute for a durable journal checkpoint.

Keep local structured logs to five rotating 2 MiB segments. Omit original paths, URLs with queries, launch/bootstrap details, cookies, credentials, raw process output, recipe contents and user search text. Provide a user-initiated diagnostic summary containing versions, capabilities, anonymized IDs, safe last phases, disk totals and failure codes. Let the user inspect it before sharing. Prove redaction with fixture-only marker strings and verify log and cache bounds during the soak test.
