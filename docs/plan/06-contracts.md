# 06 · Request, presentation and native contracts

[UX](05-experience.md) · [Operations](04-operations.md) · [Input rules](11-validation.md)

## Wire conventions

- Use existing Laravel **web** routes, `HandleInertiaRequests`, `inertia::render`, typed `#[laravel::query]` / `Query<T>` and `#[laravel::input]` / `Valid<T>` last. Declare authorization on every request input and enforce the desktop boundary before any native action. Keep the `web` CSRF check. Use `Inject<Tauri>` and an injected desktop runtime. See the installed `handlers.md`, `validation.md`, `csrf.md` and `inertia.md`.
- Use snake_case input names in forms/query strings, camelCase on page props, lowercase underscore enums and UTC timestamps. `key` is a 32-hex public ID, `hash` is a full 64-hex digest. Validate both at the boundary. IDs resolve only in the current OS user's registry. No path, shell command or private manifest is a client parameter.
- Resource-oriented `index`, `show`, `store`, `update`, `destroy`. Register before the existing fallback. `{key}` below is a URL placeholder, not an assertion about macro syntax. Use typed `Params` or binding with explicit public-key lookup; never trust a supplied numeric row ID.
- `Link` for visits; Inertia `<Form>` otherwise, `useForm` for gestures, dialog control and other programmatic submissions. Success uses a redirect to a GET, including asynchronous work. Do not return a bare JSON `202` to an Inertia visit. Only `icons::show` serves file bytes. Do not add a parallel management REST or Tauri invoke API.
- `GET /` is the shared render entry. In desktop mode every other management endpoint requires the live guarded desktop runtime. A test fake must be explicitly injected by a test application. Detached web mode returns `404` for management resources, with no database, filesystem, network or process effects from those actions. Keep starter `/api/version` and `/up` separate.

## Routes

Paths are relative to the guarded origin. Common controls: `request_key` is a fresh action ID generated once per submit (16 random bytes hex; reuse on transport retry); `revision` is a positive version, not a timestamp. `→ activity` means redirect to `/activity/{operationKey}` for one accepted operation and `/activity` for a batch.

| First card | Method / path | Handler under `src/http/handlers` | Input → result |
|---|---|---|---|
| S01 | `GET /` | `catalog::index` | Empty shell first; later `q`, `page`, `show_sources`, `source_key?`, `catalog_revision?` → `Catalog/Index` |
| S02 | `GET /installed` | `installations::index` | `page`, optional `q` → `Installed/Index` |
| S03 | `GET /activity` | `operations::index` | `page`, optional `filter` of `active`, `attention` or `finished` → `Activity/Index` |
| S03 | `GET /activity/{key}` | `operations::show` | Key, optional `detail_page` → `Activity/Show` |
| S03 | `POST /operations/{key}/choices` | `operation_choices::store` | `revision, choice_id` → resolve again, activity |
| S03 | `POST /operations/{key}/confirmations` | `operation_confirmations::store` | `revision, plan_digest, acknowledgements[]` → conditional enqueue, activity |
| S03 | `POST /operations/{key}/cancellations` | `operation_cancellations::store` | `revision` → safe request or reason, activity |
| S03 | `POST /operations/{key}/reconciliations` | `operation_reconciliations::store` | `revision` → re-observe existing intent, activity |
| S04 | `POST /file-selections` | `file_selections::store` | `request_key` only → picker, activity or return on dismissal |
| S05 | `POST /installations/{key}/launches` | `installation_launches::store` | `request_key, revision` → launch the recorded copy once, back with status |
| S05 | `POST /installations/{key}/reveals` | `installation_reveals::store` | `revision` → reveal the derived private app directory, back |
| S05 | `POST /removal-plans` | `removal_plans::store` | `request_key, installation_key, revision, mode` → activity; `remove` from S05, `missing_entry` from S06 |
| S06 | `POST /installations/{key}/checks` | `installation_checks::store` | `request_key, revision` → [check one installed copy](04-operations.md#checking-an-installed-copy), activity |
| S08 | `GET /repositories` | `repositories::index` | `page` → `Repositories/Index` with inline add/edit fields |
| S08 | `POST /repositories` | `repositories::store` | `request_key, definition` → source-change review |
| S08 | `PATCH /repositories/{key}` | `repositories::update` | `request_key, revision, definition` (full typed replacement incl. enabled) → diff review |
| S08 | `DELETE /repositories/{key}` | `repositories::destroy` | `request_key, revision` → retirement review |
| S09 | `POST /repositories/{key}/refreshes` | `repository_refreshes::store` | `request_key, revision` → coalesced `catalog_sync`, activity |
| S09 | `POST /install-plans` | `install_plans::store` | Exact offer; S21 adds auto selection. See input union below → activity |
| S09 | `GET /icons/{hash}` | `icons::show` | Only a known referenced, re-encoded PNG or `404` |
| S18 | `POST /directory-refreshes` | `directory_refreshes::store` | `request_key` → `directory_sync`, activity |
| S18 | `POST /popular-repositories/{preset}/additions` | `popular_repository_additions::store` | `request_key, directory_sequence, preset_digest` → one-click validated add or fresh review if changed |

**S22 packaged runtime contract.** Native packages install `/usr/bin/aio-pac-manager` (symlink) to the real `/usr/lib/aio-pac-manager/aio-pac-manager` with sibling `public/` and `resources/views/` read-only. The executable accepts `--version` and the existing `--launch <key>` fast path; its normal launch resolves the resource base from the executable before Laravel boot, ignores `.env` development values, binds the loopback server under the production CSP and keeps all mutable state under the per-user XDG data root. Package identity remains `com.kp.aiopacmanager` and version `0.1.0` across Cargo, the lockfile and `tauri.conf.json`.

Implement only the routes needed at the current card. The native drop callback calls the intake action directly in the trusted process. There is deliberately no `POST /drop` that accepts a local path. A global **Refresh** control submits bounded per-source refreshes using the same action, or opens the source selector when multiple targets are available.

## Request types

```text
CatalogQuery = {
  q?: text, page?: positive integer (default 1), show_sources?: 0|1,
  source_key?: key, catalog_revision?: positive integer
}
NewInstallPlan =
  { request_key, app_key: hash, policy: "exact", offer_key: hash,
    generation: key, source_revision: integer }
  OR { request_key, app_key: hash, policy: "auto", catalog_revision: integer }
Choice = { revision: integer, choice_id: key }
Confirmation = { revision: integer, plan_digest: hash,
                 acknowledgements: exact set of the plan's required codes }
SourceWrite = { request_key, revision?: integer,
                definition: typed definition from the repository contract }
```

Require **all** and only the plan's required acknowledgement codes at confirmation. Missing/extra codes cannot authorize a change. Disallow mixing exact and auto fields; validate the offer actually belongs to `app_key`, is visible at the stated generation, and matches the source revision. Treat `catalog_revision` as an optimistic read guard. Affected form fields are revalidated server-side even when disabled in the UI. Clear stale `choice_id` sets on every revision.

Request keys for picker batches: record one in-flight request per window, derive stable per-item keys for that batch, and keep a bounded set of recent completed picker/launch requests for duplicate navigation. Do not persist file paths. A native drop gets new server-generated keys. Repeated actual drops of the same contents are distinct previews; ownership still prevents duplicate installs.

## Page projections

These are type sketches. Use `resources/js/types/manager.ts` only for shared data and define single-page props with their page. Lists are paginated (default 30, maximum 50); include `page, hasNext, total?`. `?` means conditionally provided; encode known absence as `null` when a field is always present. Never infer authorization from a missing field.

```text
Manager = {
  mode: "preview" | "desktop", readiness: "initializing" | "ready" | "repair",
  capabilities: [{ provider, profile, available, reasonCode? }],
  activeCount, attentionCount, lastIntake?: { batchKey, operationKeys[] },
  catalogRevision?, connection: "unknown" | "offline" | "online" | "metered"
}
CatalogRow = {
  appKey, name, summary, iconUrl: string|null, offerCount,
  installed: [{ installationKey, version, provider, revision }],
  canAutoInstall, offers?: OfferSummary[]
}
OfferSummary = {
  offerKey, generation, sourceKey, sourceRevision, sourceLabel, provider,
  profile, version, arch, channel, downloadBytes: integer|null,
  trust, canInstall, canAutoInstall, reasonCode?
}
InstallationRow = {
  installationKey, revision, appKey, name, provider, profile, version,
  sourceLabel, state, locationLabel, providerLocation, iconUrl, problemCode?,
  canOpen, canRemove, canReveal, canCheck, retainedDataLabel
}
ActivityRow = {
  operationKey, revision, kind, label, state, phase, progressPermille: integer|null,
  canCancel, canReconcile, updatedAt, failure?: { code, message, nextAction }
}
RepositoryRow = {
  sourceKey, revision, kind, profile, label, enabled, managed, trust,
  definition?, locallyEdited, lastAttemptAt?, lastSuccessAt?, stale, errorCode?,
  offerCount, installationCount, canEdit, canRetire
}
```

| Page | Props beyond shared `name`, `status`, `errors` and `manager` |
|---|---|
| `Catalog/Index` | `groups` page, `filters` (`q`, `sourceKey`, `showSources`), `sourceFilters` (`sourceKey`, `label`, `kind`, `profile`, `enabled`, `reasonCode`, `offerCount`), `catalogRevision`, `total`, `page`, `perPage`, `hasNext`, optional `notice`, `catalogStatus`. When collapsed, omit bulky offer details but retain the source count; approved automatic groups render the default Install form (`policy=auto`, `catalog_revision`) and expanded rows retain one exact action per offer. `q` is capped at 128 Unicode scalars and 8 non-empty tokens after NFKC/lowercase/whitespace normalization; a stale `catalog_revision` or disabled/unavailable `source_key` returns page 1/empty results with a notice. |
| `Installed/Index` | `installations` page, `filters`, optional `externalSummary`. Relative/abbreviated location labels; reveal via key. |
| `Activity/Index` | `operations` page, `filter`; group multiple intake items by batch without claiming atomic batch success. |
| `Activity/Show` | `operation`, `choices[]`, `review?`, `eventPage`, `result?`. Include choices only while awaiting a choice, actionable review only for its live revision. |
| `Repositories/Index` | `repositories` page, `availableProfiles`, `popular?`, `directoryStatus?`, and `guestRuntimes` (`id`, `family`, `release`, `managerVersionRange`, `nativeManagerVersion?`, `baseDownloadBytes`, `optionalTool`). Never ship private signing material or executable configuration. |

## Review contract

Example projection for a manual source choice. Example bytes and identifiers are illustrative; `locationLabel` is display-only.

```json
{
  "operation": {
    "operationKey":"2c28e6b1306e4df8be6eb5d273760f93",
    "revision":4,"kind":"install","label":"Clock","state":"awaiting_review",
    "phase":"resolve","progressPermille":null,"canCancel":true,
    "canReconcile":false,"updatedAt":"2026-12-12T10:00:00Z"
  },
  "choices":[],
  "review": {
    "planDigest":"1212121212121212121212121212121212121212121212121212121212121212",
    "expiresAt":"2026-12-12T10:15:00Z",
    "name":"Clock","version":"1.2.0","arch":"x86_64",
    "provider":"apt","profile":"ubuntu","sourceLabel":"Ubuntu main",
    "trust":"verified","selectionReason":"explicit",
    "locationLabel":"apps/1b17d5a02f5d4cf9ad5da4c16265fe82/",
    "downloadBytes":65011712,"requiredBytes":193986560,
    "effects":["Create a private Ubuntu app image","Add a launcher"],
    "requiredAcknowledgements":[],"warnings":[],"dependencyCount":8
  }
}
```

Corresponding form body to the operation's confirmations resource:

```json
{
  "revision":4,
  "plan_digest":"1212121212121212121212121212121212121212121212121212121212121212",
  "acknowledgements":[]
}
```

An automatic plan additionally projects `selection`: chosen exact identity, measurement time, candidate/eligible counts, per-candidate reason codes/estimates, probe bytes/origin count, cache/recent-measurement flag, comparison mode, explanation and reason code. It stores no origin URLs, response bodies or network identifiers. `POST /install-plans` rejects mixed exact/auto fields, rechecks `catalog_revision`, accepts only `policy=auto` with `request_key, app_key, catalog_revision`, and rechecks the chosen source/offer/pin before apply.

Removal review replaces download information with exact identity, retained data and affected artifacts. A source-change review uses old/new typed fields and impact. AUR adds a bounded file manifest and reviewable, escaped recipe content, never arbitrary filesystem reads. See [AUR](08-subsystems.md#aur).

**Provider additions use these same resources.** S07.a reports the detected family and availability even when install is disabled. S17.a adds the native revision and libc to the guest review; S17.b adds release, build tag, script names and prerequisite status. Keep operation choices opaque. The server resolves each entry again at confirmation.

After S24, project Snap scope, publisher, revision, confinement, permissions and retention summary as display fields. Require `system_snap` on both system install and removal reviews; the server checks Q11 capability and the current instance separately. Only native intake can pair an [assertion](15-snap.md#local-intake). No client-supplied daemon action, change ID, assertion bytes, local path, privilege token or system-scope switch. S26 rejects automatic selection of any Snap offer even on direct requests.

For Phase 2 see [typed update requests and projections](16-updates.md#request-and-review-shapes) and [advisory refresh](17-advisories.md#feed-and-provenance). The [CLI](18-cli.md#execution-and-locks) has a local native entry point, so it needs no changes to the web/API trust boundary or CSRF policy.

## Native bridge

1. Keep `main` as the single intake window. Use `Desktop::configure_tauri` to register `Builder::on_window_event` and match `WindowEvent::DragDrop`. The pinned `tauri-runtime-wry` 2.13.0 routes `WindowContent` drops through a synthesized **window** event; child webviews use `WebviewEvent`. Check the pinned source when upgrading. Do not handle both paths for the same drop.
2. On native Enter/Leave notify the page using fixed events `aio:drag-enter` / `aio:drag-leave` only. Ignore high-frequency Over events for a window-wide target. On Drop clear the overlay, copy the owned `PathBuf` list into the async task and use `laravel_rust_tauri::scope` with the live app handle to call [intake](07-intake.md#intake). Never block the GUI event loop on file reads. Reject unready or detached state.
3. `POST /file-selections` calls `tauri.dialog().file().pick_files().await` in Rust. The vendored fake supports `script_open_files`. A cancelled picker returns without enqueue. Validate each selected item with the same action as Drop. A picker report containing no usable paths is distinct from permission to submit an arbitrary alternative path.
4. After a committed change, notify the page through a **constant** `main_window().eval` dispatch of `aio:changed`, with no interpolation or payload. Limit all such bridge scripts to reviewed literal event names. This signal grants no capabilities; it merely causes an authenticated read. No remote JS bridge, broad remote-origin permission, raw file event listener in JS, or HTML file upload is needed.
5. Mount one listener in the persistent layout. Coalesce signals; reload `manager` and only dirty page props with Inertia partial visits. On mount/focus also reconcile the current activity list so a lost signal is harmless. Use `usePoll(1000, {only: [...]}, {autoStart:false})` while visible work is active; stop when hidden, idle, awaiting the user or unmounted. Refresh immediately on focus. Preserve unsaved forms. `lastIntake.batchKey` prevents reopening a previously seen review.
6. Keep pointer-based internal gestures distinct from OS native DnD. Never supply paths or bytes to the WebView just to animate a drag. Test the real window, Nautilus and Dolphin under [X01](13-scenarios.md#x01); synthetic DOM events only test the rendering layer.

## Failure responses

| Failure | Inertia/browser contract | Required assertion |
|---|---|---|
| Detached access, unknown key | `404` after middleware; mismatched origin, missing desktop transport authorization or failed web CSRF yields `403` on guarded transport | No actor reached, no state changes; no redirect revealing a private identity. |
| Invalid form | Redirect back with `errors` on the exact input. An explicit JSON test request for input validation uses framework `422` with field errors. | Invalid `offer_key`, `definition.base_url`, `choice_id`, etc. are actionable; preserve safe form fields. |
| Duplicate or stale action | Same intent → current operation. Changed intent/revision → redirect with typed conflict feedback and fresh props. Do not repurpose Inertia's asset-version conflict response. | One durable effect; no retries from stale Back navigation. |
| Domain failure after enqueue | Redirect still points to operation; subsequent GET contains `failure.code`, safe localized message and `nextAction`. | Verify exact terminal/repair state, history, provider calls and files, not merely HTTP success. |
| Unexpected failure | Generic error page with correlation key, redacted log. | No raw command, request body, selected path, token, stack or credentials in the UI. |

Form validation is separate from authorization and postcondition checks. A disabled button is never the implementation of any of these rules.
