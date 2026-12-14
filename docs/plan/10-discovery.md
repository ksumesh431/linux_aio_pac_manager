# 10 · Catalog, fuzzy search, icons and network choice

[Source sync](09-repositories.md#catalog-sync) · [Page props](06-contracts.md#page-projections) · [E19](13-scenarios.md#e19) · [E20](13-scenarios.md#e20) · [E21](13-scenarios.md#e21)

## Identity

**Do not deduplicate by a name, icon, domain substring or fuzzy score.** “Clock” from three repositories may be two different applications. Grouping and automatic substitution require positive, versioned evidence.

1. Construct the exact [offer key](03-storage.md#identity-rules). Validate provider, profile, architecture, channel, native ID, source identity and artifact pin. Exclude disabled, retired and non-current generations from active reads. Preserve unavailable offers with a clear reason when showing sources.
2. Until S19, group only within a single source/native identity. Use `H("single-v1", sourceKey, profile, provider, nativeId, arch, channel)` as `appKey`. Keep raw versions on offers, and let the native adapter choose the recommended version within its own version scheme.
3. S19 adds a small reviewed **mapping registry** shipped with the release. An entry maps `(trusted publisher or pinned source identity, profile, nativeId, channel, arch)` to `(canonicalId, edition, releaseLine, autoAllowed)`. Verify a known AppStream component ID against that registry; a self-asserted ID from a custom source is insufficient. Keep upstream identifier spelling. Map beta/nightly/forks separately. Record the registry version in cache invalidation and selection evidence.
4. For a proven match, `appKey = H("group-v1", canonicalId, edition, arch, channel)`. A group can be displayed together while automatic substitution is further restricted to the same reviewed `releaseLine` and user policy. Do not compare DEB, RPM, Arch and Flatpak version strings lexicographically. If compatibility cannot be established, require manual choice.
5. Index source key and installed app associations separately. When the mapping changes rebuild affected display associations without rewriting historical origin, ownership key or receipt. A previously installed app remains accessible even if no source currently lists it.
6. Use one stable row per group. Choose display name, summary and icon from the curated canonical metadata, then the highest trusted usable source, then the native display ID. Prefer installed metadata for an installed local copy. Use deterministic tie order by stable source identity and offer key. Expose each eligible and ineligible offer when expanded, with version, reason and manual action.

**Acceptance example:** the reviewed `org.example.Clock` maps to the official Flatpak and a verified Ubuntu offer; both stable x86-64 releases are on the same line. Another source publishes a similarly named `clock` without registry evidence. Expect two rows, the first with two sources, never three interchangeable candidates. An AUR build may be grouped on evidence, but still requires manual selection.

**S19 implementation.** `services/catalog_identity.rs` shipped registry version 1; S21 bumps the registry to version 2 with the same identity rules, adding the fixed test-only controlled-origin portable fixture pair. It records the fixture `desk-clock` pair and the official Debian/Ubuntu `gedit` pair (`48.1-4` in Debian trixie main, `46.2-2` in Ubuntu noble universe). Lookup requires the pinned endpoint key, profile, native id, native channel and architecture. The group key uses a separate group channel so Debian `trixie` and Ubuntu `noble` can share the stable group; beta channels and foreign architectures do not. `services/catalog.rs` projects the group columns at sync time, remaps in bounded batches when `catalog_state.identity_version` is older than the registry, groups in SQL before pagination, and joins exact offers and installed associations only for the current page. A custom source that copies the name or native id remains single-source.

## Icons

- Prefer a verified local portable/Flatpak icon or verified repository-provided AppStream icon. Catalog import has a small, bounded icon queue; no WebView request directly targets a publisher URL. Do not fetch an icon to decide eligibility.
- Decode only allowed raster formats with byte and pixel limits, validate dimensions before allocating, strip ancillary data and re-encode a small PNG (e.g. 96×96). Reject active markup, external references and untrusted SVG. Use trusted bundled fallback glyphs. If only a theme name exists, map via a local bounded lookup, never a supplied host path.
- Cache by SHA-256 of normalized PNG bytes. `GET /icons/{hash}` requires a known reference and returns `image/png`, `nosniff` and a private immutable cache policy. A malformed/missing icon yields the local fallback, never a broken row or a new unverified download. Keep catalog LRU separate from installed icons in receipts.

## Search

**S20 baseline algorithm:** local, deterministic, typo-tolerant Rust search. No remote keystrokes or search daemon. The normalized index is disposable. Measure against [the budget](12-testing.md#budgets) before adopting a heavier search dependency.

**S20 implementation.** `services/search.rs` owns normalization, query caps and the score table; `services/catalog.rs` builds a compact arena-backed index from active offers in 500-row batches, caches it on the per-application `SearchIndexState` keyed by `catalog_state.revision` and `NORMALIZATION_VERSION` (1), and swaps once per revision. Matching happens on normalized name, verified alias and native/canonical id forms with field penalties and stable `normalizedName, appKey` ties; browse order is the same normalized order. Only the current page’s exact offers and installed associations are joined after scoring. `malloc_trim(0)` returns the disposable build maps before steady state. No persistent projection or migration was needed; the measured release fixture (`tests/search.rs`, ignored `search_budget_100k`; `tests/fixtures/search/seed.py` for native runs) stayed under the offline memory and latency budgets without a SQLite search projection.

### Index construction

1. For active groups load only `appKey`, display name, verified aliases, known component/native IDs and stable source filters in bounded batches. Keep detailed offer records, descriptions and images out of the matching loop. Limit aliases to 8 distinct values per group. Sort by normalized display name then `appKey` once.
2. Normalize names and queries identically: Unicode NFKC, lowercase with Unicode rules, trim, collapse whitespace, and derive an additional word form splitting whitespace and `._-/`. Retain a literal variant for names such as `C++`, `g++`, `a.b` and identifiers. No removal of all non-Latin letters. Test composed/decomposed characters. Keep original display strings.
3. Start with compact immutable normalized arrays and an index of group positions by leading token/prefix. Cache by `catalog_state.revision` and normalization version. When a generation changes build new data in bounded background chunks, then swap once. For an index exceeding the measured memory budget, store compact normalized keys in a rebuildable SQLite projection and stream matching chunks; benchmark before changing the algorithm. Do not load a full catalog into React.
4. Search the visible current revision, not stale eligibility from an old index. A rebuild may serve a clearly identified previous snapshot for display only with current eligibility rechecked. On a revision change between pages, return to page 1 with a notice. Bound concurrent searches, discard superseded responses and honor input composition.

### Ranking specification

`q` is at most 128 Unicode scalars and 8 nonempty tokens. Empty query uses stable alphabetical browse order. For nonempty queries, derive all applicable field matches and keep the **best** per token per group. Every query token must match. Prefer larger numeric scores:

| Match | Base |
|---|---:|
| Whole normalized query exactly equals full name, component ID or native ID | 1000, outranks token scoring |
| Whole normalized query exactly equals a verified alias | 950, outranks token scoring |
| Token exactly equals a field word | 900 |
| Token is a prefix of a word | 800 |
| Token occurs contiguously within a word | 700 |
| Token length ≥3, one insertion/deletion/substitution or adjacent transposition from a word | 600 |
| Token length ≥3, ordered subsequence in one word, with at most 3 skipped characters between first and last matched character combined | 500 minus 10 per skipped character |

For token scoring subtract 0 for display name, 10 for verified alias, 20 for native/component ID. Use integer floor of the mean best token scores. Tie-break by exact whole-name match, then normalized display name, then `appKey` ascending. Do not boost popularity or network speed. Use a bounded two-pointer check for one-edit distance and an early length test; measure a full typo fallback before introducing a trigram index. Prefix acceleration must not drop valid typo/subsequence matches. Score, group and sort **before** paginating. Fetch details for just the current page in bounded queries.

| Query | Fixture set | Expected result |
|---|---|---|
| ` CLOCK ` | Clock, Clockwork, Alarm Clock | Clock first (1000); Alarm Clock word match (900) before Clockwork prefix (800). |
| `clcok` | Clock, Cloud | Clock via adjacent transposition; Cloud absent. |
| `clok` | Clock, Clocks | Clock via one edit; Clocks can only score a lower subsequence. |
| `gmp` | GIMP, Map | GIMP via one missing letter. A two-letter query never invokes fuzzy matching. |
| `c++` | C++, C, C++ Tools | C++ first. Punctuation is not discarded into C. |
| `café` | Café, Cafe | Composed and decomposed Café normalize equally. Cafe may match only as a lower-scored typo. |
| `paint qt` | Qt Paint, Paint | Only the item matching both tokens. |
| no query, matching names | Two groups named Clock | Two rows if unproven identity; stable key breaks ties across repeated visits. |

### Interaction semantics

Use `q`, `source_key`, `page`, `show_sources`, `catalog_revision` from the route query. Start page 1 on a new query/filter, use history replacement for typing, preserve query, scroll and focus on source toggle. Cap results at the query contract. An explicit per-source action submits the precise `offer_key`, `generation` and `source_revision`. A hidden or expired offer never becomes valid because it was in a previous browser history entry.

## Selection

**S21 default Install** chooses the eligible option with the best estimated transfer on the current network. It runs on the action, never on catalog render, per row, per keystroke or as a periodic speed test. The objective is time to obtain verified bytes, not CPU build time or installed size.

### Eligibility before measurement

1. For `policy=exact` resolve that offer only and validate it. Never auto-fallback from a user's explicit selection. A local drop is also exact. If an install already owns the slot, offer Open or show conflict.
2. For `policy=auto` re-read the current app group and catalog revision. Consider only enabled, non-revoked, current, verified sources matching the intended publisher, edition, channel, release line, architecture, available provider and viable profile. Enforce disk requirements, target restrictions, fresh artifact pins and no unexpected replacement/downgrade. Exclude AUR recipes, unsigned local artifacts, unapproved custom keys, unknown equivalent identities and unsupported prerequisites.
3. A sole eligible offer needs no comparison; still verify connectivity or complete local availability. A completely cached verified candidate with all dependencies and base bytes available has transfer cost zero. If offline, only those candidates may proceed. Otherwise show **Connection required**. No eligible automatic choice but manual possibilities → **Choose a source** with reasons.
4. If the network is metered and measurement is disabled, use a valid fresh sample for that network or show manual choice. Never turn off verification to enable automated selection. Show when a large missing base affects the download. Unknown free space is not “unlimited”.

**Additional provider cases.** Count the Void base and every missing XBPS dependency, including the selected revision. For Slackware require a proven prerequisite set on the exact base and include the full build tag in the offer. An unknown requirement blocks installation. The [Snap extension](15-snap.md#store-input) changes system scope: expose its manual offer only, even for a verified match. Exclude it **before** probes, even if cached or the only source. A source toggle cannot change that policy.

### Measuring

- Derive the actual delivery origin(s) from approved artifact and dependency locations, not a user-supplied testing URL. Prefer recent observations of real verified transfers on that origin. Use a small HTTPS range read of an approved representative object for a missing sample; if the server ignores Range, close at the cap. No ping, uploads or public third-party speed test. A HEAD response alone measures latency, not throughput.
- Bound each action to **6 distinct origins**, at most **3 simultaneous requests**, **64 KiB per origin**, **1.2 s per probe**, **2.5 s overall**. Reuse samples for identical endpoint scope and network epoch up to 30 seconds. Discard on connection change, sleep/resume, proxy change, source revision change or relevant error. If the runtime cannot detect a network change reliably, take a fresh sample at click instead of reusing an old network's data.
- Measure first-byte latency `t_ms` and payload bytes per second `v` with a monotonic timer. Require valid HTTPS, expected response type and at least 16 KiB of meaningful payload and nonzero elapsed time for a throughput observation. Exclude captive/error pages, redirects to unapproved origins and invalid/truncated samples. A small metadata file may supply availability but not invented speed. For multiple valid recent samples use the median of up to three per field.
- A timeout, DNS failure or failed transport is unavailable for the decision. An origin that is reachable but not measurably comparable is `unknown`. Do not issue an unbounded probe list: when more than six unmeasured origins are necessary, ask the user to narrow the sources. Coarse connection state and samples are held in memory; do not store network names or query history.

### Deterministic scoring

```text
for each approved candidate:
  missingBytes = sum(uncached app + dependency + runtime + base bytes)
  group downloads by verified delivery origin
  if every candidate has known sizes and each origin a valid sample:
      estimateMs = sum(t_ms + ceil(1000 * missingBytesForOrigin / v))
  else if every remaining reachable candidate has one measured origin
          and some sizes are unknown:
      estimateMs = t_ms + ceil(1000 * 1_048_576 / v) for ALL candidates
      label comparison "estimated speed for equal data", not an app ETA
  else:
      require an explicit source if unknown data could change the winner
```

Use checked wide integer arithmetic, skip origins with zero missing bytes. Never divide by zero. Treat estimates within `max(50 ms, 5% of fastest)` **of the minimum** as tied. Among ties prefer fewer known bytes, then stable provider/profile/source identity and offer key. Use the same tie rule for all cached candidates. A known offline/timeout candidate is excluded, distinct from an unmeasured reachable candidate. If only one viable candidate remains explain **Only reachable verified source**. If none remains report why and offer retry or explicit selection.

Store selection evidence in the plan: chosen exact identity, measurement time, candidate count, eligibility reason codes, rounded estimates, cache flag and explanation. Do not store raw response bodies, sensitive URLs or network identifiers. Freeze it for review. An expired plan remeasures; a changed material source or failed download requires a new review. Never switch provider mid-install.

### Worked examples for tests

Use a fake monotonic clock and transport; `MiB = 1,048,576 bytes`. All figures below are deterministic, not observed speed claims.

| Case | Input | Expected |
|---|---|---|
| Fast bandwidth beats latency | A: 20 MiB, 80 ms, 10 MiB/s. B: 20 MiB, 20 ms, 4 MiB/s. | A = 2,080 ms, B = 5,020 ms; choose A. |
| Network changed | Same sizes; A now 2 MiB/s, B now 8 MiB/s. | Invalidate previous samples. A = 10,080 ms, B = 2,520 ms; choose B. |
| Base cost | A: 20 MiB plus 180 MiB missing base at 10 MiB/s + 80 ms. B unchanged from first case. | A = 20,080 ms. B wins. Cached base reverses result. |
| Equivalent estimates | A: 20 MiB, 20 ms, 10 MiB/s. B: 10 MiB, 60 ms, 5 MiB/s. | 2,020 vs 2,060 ms, within 101 ms. Fewer missing bytes → B. |
| Unknown size | A unknown, B known. One measured origin each as in first case. | Equal-data comparison: A = 180 ms, B = 270 ms. A wins; no full-app ETA. |
| Bad or missing alternatives | Untrusted C is fastest; only A cached; B unreachable. | C never probed; A wins even offline. Without a complete cache, offline blocks. |
| Explicit selection | Exact B while A is faster; B then fails. | No probe or switch to A. Indicate B failed, offer a new choice. |
| Ambiguity | Two reachable unknown-speed origins, or a required seventh unmeasured origin. | No fabricated winner; expand manual choices. |

**S21 implementation.** `services/selection.rs` implements the eligibility gate, bounded `ProbeTransport` and `MonotonicClock` seams, HTTP range probes, 6-origin/3-concurrent/64-KiB/1.2-s/2.5-s limits, in-memory 30-second/3-sample cache, deterministic scoring, tie/equal-data/offline/metered rules and evidence projection. The handler `install_plans::store` performs measurement only on an `policy=auto` Install action, rejects mixed exact/auto fields, rechecks `catalog_revision`, and records chosen exact offer plus evidence in `Intent`/`Plan`; `apply_operation` calls `selection::recheck_plan` so a changed source/offer/pin fails `selection_stale` before apply. Production uses a fresh action epoch because connection-change detection is not reliable; shared-origin reuse and 30-second expiry/error invalidation are covered by the state seam tests. The fixed fixture under `tests/fixtures/network/` supplies the test-only CA/server certificate, portable tar and seed script for live origins.
