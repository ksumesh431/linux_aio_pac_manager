# 05 · Desktop experience and interaction contract

[Requirements](01-requirements.md) · [Routes, props and events](06-contracts.md) · [Accessibility acceptance](13-scenarios.md#x07)

## Shell

Design for a person who has a package in hand and a person who knows only the app's name. The first action for either should be visible without opening settings. Keep the window's native decorations and ordinary window controls. Treat “Mac-like” as direct manipulation and simple feedback; follow Linux desktop conventions for menus, shortcuts and file handling.

```text
┌ AIO PAC Manager ─────────────────────────────────────────────────────────────┐
│                   [ Search applications…                    Ctrl+F ] [Open] │
│ Discover          ───────────────────────────────────────────────────────── │
│ Installed         Applications                             [Show sources □] │
│ Repositories      [ Drop an app package here · or choose a file           ] │
│ Activity   1                                                                │
│                   ◉ Clock              Time and alarms           [Install]  │
│                     2 sources · Stable                                      │
│                   ◉ Sketch             Draw and annotate         [Open]     │
│                     Installed · AppImage                         [More…]    │
│                                                                             │
│ Offline           Last refreshed yesterday                   [Refresh]      │
└─────────────────────────────────────────────────────────────────────────────┘
```

- Start with `layouts/ManagerLayout.tsx`, `pages/Catalog/Index.tsx`, and the existing `Error.tsx`. Add functioning navigation only as its card lands. Use page-level data, small shared props and `Link` for internal navigation. Do not paint fake successful installs, placeholder counts or dead actions in a release.
- At 1180×780 use a 176–208 px navigation rail, one main column and a review pane or dedicated page. At 800×560 switch to compact labeled navigation; use a full-width review, stacked row actions and a scrollable body with reachable primary action. At 200% zoom allow a single-column reflow. Keep query, selection and activity accessible without page-wide horizontal scrolling.
- Use system UI fonts, CSS theme tokens in `resources/css/app.css`, neutral surface colors, one accent, local monochrome controls, 40–48 px app icons, clear section labels and compact rows. Reserve icon space so images do not shift text. Render remote descriptions as text. Use current color scheme, reduced motion and high contrast preferences.
- No tray-only feature. Window close should leave the app accessible or exit when idle; GNOME without an indicator must not strand it. Show operations in the window. Notifications are optional complements and must not be required for completion.
- A first run without sources offers **Open package** and, once implemented, **Add repository**. Offline and unconfigured are different states. Browser preview says **Desktop required for installation** and has no live controls. Missing Podman does not block portable packages.

## Intake and gestures

| Interaction | Immediate visible result | Subsequent behavior |
|---|---|---|
| Drag files over the main window | Entire content becomes a single highlighted **Drop to add to Applications** target. | Only `Drop` submits. `Leave` clears it. Hover must not open files or start work. |
| Drop one valid file | **Inspecting Clock.AppImage…** and activity key. | Go to the operation review when ready, unless another form has unsaved changes; then show a non-destructive notice and link. |
| Drop multiple files | Show one batch summary and one row per item with status. | Independent plans, confirmations and errors. Invalid items do not cancel valid siblings. No hidden bulk consent. |
| Open / `Ctrl+O` | Native picker; same result as a drop. | Dismissing the dialog restores focus, creates no operation. Recommend picker if a portal cannot transfer a file. |
| Drag an app from Discover to Applications | Highlight **Install** target. | The same default plan as its button; dragging a specific offer pins it. No pathname from the page. |
| Drag a managed row from Installed to Remove | Show a distinct removal target and selected name/source. | Same removal review as the button. Escape or release outside the target cancels without a request. |
| Drop a repository descriptor | Explain that it configures a source. | Open source review, never package install. |

Use a pointer-based in-page drag for internal tiles with pointer capture and a small movement threshold (start after 6 CSS pixels, cancel on Escape, blur or `pointercancel`). Hit-test in client coordinates. It is independent of native file drag handling. Never decide that a dropped external file means removal. Suppress the trailing click after a completed gesture. Recheck the server-side identity even if the user drags a stale row.

## Review and activity

Example of the most complex routine install, using fictional package details:

```text
Install Clock 1.2?                                  [Cancel]
Ubuntu · verified repository · x86_64
Runs inside: Ubuntu profile (host packages unaffected)
Why this source: fastest verified download right now, about 4 s
Download: 24 MiB app + 38 MiB dependencies + 0 MiB cached base
Managed location: …/apps/1b17…            [Show all details]
Data: a private application home is created and kept on removal
                                             [Change source] [Install]
```

1. **Planning:** show activity phase, safe filename or app name and Cancel. Do not show a success mark for a queued task. If a provider needs a choice, show radio buttons for available target, entry or split output, with one reason per option. Never ask for a path or package command.
2. **Review:** identity and version, provider/profile, source name and policy, architecture, verified/unverified origin, estimated download/installed disk including base and runtimes, managed path, effects and preserved data. Use “unknown” rather than zero. Show the actual scope even when sources are collapsed. Provide details for dependencies, permissions and any local content that will execute when launched.
3. **Special cases:** local unsigned content is labeled as such. AUR displays a distinct **Review build files** step, pinned digest, all reviewable files, dependencies, outputs and execution implications. Acknowledgement binds the reviewed digest. Missing provider shows the prerequisite and the affected format; other formats remain usable.
4. **Choice change:** invalidate the previous digest and recalculate. For **Change source** return to the saved query with sources expanded and selected row focused; cancel or supersede the old uncommitted plan explicitly. Do not silently re-rank a confirmed selection.
5. **Running:** show stage, actual bytes when known, indeterminate state otherwise, **Cancel** only if allowed, and **View activity** when leaving the page. Use the server's `canCancel`; a disabled action explains **Finishing safely**. Refresh just the affected props. The app stays responsive.
6. **Success:** offer **Open**, **Show in folder**, **View installed**. Do not launch automatically. Removal returns focus to the next row or the empty-library action. A completed repository change links to source refresh. A failure keeps the row visible with a plain-language explanation, one corrective step and an operation reference.
7. **Activity:** newest first; active work pinned; filter active, needs attention, finished. Show when work began, current phase and sanitized history. Completion survives navigation and restart. After interrupted work, show **Checking last operation…**, then the observed outcome. Distinguish **Check again** from **Retry** and **Repair entry**.

| Input | What the user must be able to distinguish before confirming |
|---|---|
| `.tgz` / `.txz` | **Portable archive** with a selected executable versus **Slackware package** with release, build and guest-only installation scripts. Never ask the user to guess the format. A malformed package has no portable override. |
| `.xbps` | **Void Linux · glibc**, full revision, local or verified repository origin, chosen dependencies and missing profile bytes. Explain a musl mismatch as an unsupported target. |
| Snap extension | **System · all users**, publisher, channel if known, exact revision, confinement, app entry, automatic refresh and OS authorization. For missing proof, explain how to select the `.snap` and `.assert` together. Show system scope on the offer, review and installed row. |

## Installed and removal

- One row per owned installation. If an application has two copies, show provider and version on **both**. Detail shows receipt origin, managed directory, physical provider location, size where measurable, scope, health, launch and removal. Only manager-owned rows have Remove. A detected external copy can be labeled **Managed elsewhere**.
- Use `Installed/Index.tsx`, `InstallationRow`, and `RemovalTarget`. Offer Open and a clearly labeled Remove action. Dragging a row reveals the same target and highlights the exact copy, never the whole application group.
- The review should fit without a wizard: **Remove Clock (Ubuntu)?** → **Removes this app and its launcher. Keeps your documents and settings.** Show shared/runtime retention and any exact blocked prerequisite. Primary **Remove**, secondary **Keep app**; Escape keeps it. Preserve files by default. Do not use fake OS-trash language implying the package can always be restored.
- On `in_use`, ask the user to close that app and recheck. On externally changed files, preserve them and show why automatic removal stopped. If an entry is missing, show the verified state and offer a separate metadata-only cleanup when permitted by the [recovery contract](04-operations.md#restart-reconciliation).
- [S25 removal](15-snap.md#launch-and-removal) uses **Remove for all users** and **Keep app**. Explain that live snap data is removed and how to restore the retained snapshot. Show snapshot verification and daemon progress separately. Do not reuse the portable promise that settings stay in place.

## Repositories

`Repositories/Index.tsx` has **Your repositories** and **Popular**. Display target profile/release, type, label, enabled status, trust, last successful refresh, package count and errors. Distinguish unmanaged Flatpak remotes. Each editable row has **Edit**, **Refresh**, **Disable/Enable**, **Remove**. Preserve focus and form input after validation errors.

- **Add custom:** choose type and target first, then show only that type's fields. Explain required signing material and endpoint. **Review changes** shows normalized endpoint and affected target. No free-form command, configuration file, raw keyring path or arbitrary hook editor.
- **Edit:** show old → new values for endpoint and trust changes. A preset edit marks a local override. Identity-changing changes require a new source. A stale revision shows **Repository changed; reload it before editing** and preserves the draft separately.
- **Popular:** say when checked and whether the list is stale. A fresh eligible preset has one **Add** action and a separate **Edit first**. On success the row becomes **Added** and links to its local copy. Pending, already present, incompatible, locally modified, stale and revoked states have distinct labels. A refresh does not auto-add or overwrite anything.
- **Removal:** show number of affected offers and installations. Disabling affects future discovery. Removal must explain retained installations and block in-use protected provider remotes. Never imply removal of a repository removes its apps.

## Search and sources

- Search at the top of Discover, debounce 150 ms after composition ends, avoid stale responses, restore query and scroll on Back. `Ctrl+F` focuses/selects the search box, Escape clears a query when no dialog is active. Empty query shows a stable first page; no matches offers **Clear search** and, if needed, **Refresh repositories**.
- One row per proven group. **Show sources** expands inline offers without losing order, position, query, focus or selected app. With sources collapsed show a source count; with them visible show each provider, repository, version/architecture, profile, trust, estimated bytes, availability and manual action or reason disabled.
- Before S21 only explicit selection is actionable. After S21 **Install** starts the best-source plan; clicking **Install from [source]** always pins the exact offer. Never replace a failed manual choice. A current installation changes the primary action to Open; **Other sources** still permits an explicit separate copy in a different slot.
- While measuring show **Comparing available sources…**. The review states the chosen source and why, including “already downloaded”, “lowest estimated download time”, “using recent measurements”, “no reliable comparison—choose a source” or “offline”. Do not present an invented speed.

**S19 implementation.** Discover shows one row per reviewed group with a source count and offer count, a source filter, a simple name/native-id query and pagination. **Show sources** expands inline exact offers; **Hide sources** collapses them without losing the query or page. Each expanded offer has its own **Install from [source]** form carrying the exact offer key, generation and source revision. Offer rows are draggable in-app; dropping one posts the same exact plan. An installed group shows its version and a link to the installed copy while other source actions remain available. Before S21 the grouped badge is informational only; there is no automatic install.

**S20 implementation.** `components/SearchBox.tsx` is a controlled search field with a 150 ms composition-aware debounce, immediate cancellation of an older in-flight visit, replacement history while typing and a pushed history entry for an explicit Search submit. `Ctrl+F` focuses and selects the field; Escape clears when no dialog is open. The results region carries `aria-busy`, a live **Searching…** status, stable empty/no-match/disabled-source messages and a **Clear search**/source reset. Source chips include disabled sources with a reason and stay keyboard-focusable only when enabled. `components/AppIcon.tsx` renders a known icon URL with an error fallback to a decorative local glyph; current catalog rows all use the fallback. IME composition does not trigger a request until composition ends, and the last query always wins over a delayed older response.

**S21 implementation.** Approved grouped rows with a current compatible offer show a primary **Install** button posting `policy=auto` with `request_key`, `app_key` and `catalog_revision`; while probes run the button reads **Comparing available sources…**. Exact **Install from [source]** forms and drag remain the manual override and pin their exact offer without probing. Ineligible groups keep the manual badge and require source expansion. The review page renders a **Source selection** section with chosen source/version/arch, explanation, comparison mode, measurement time, candidate/eligible/origin counts, probe bytes, cache/recent-measurement state, per-candidate state/reasons/estimates and an explicit manual-override note. Offline, metered-disabled, captive and unreachable outcomes return plain status messages and leave catalog pages usable.

**S22 implementation.** The Repositories page shows an **Optional Podman guest runtimes** panel from embedded profiles with each family/release, pinned package-manager range/version and base download size; it states that Podman is optional and portable/AppImage/Flatpak work without it. Packaged first run creates private XDG directories, the database and a 0600 `.app_key`; first migration and navigation are offline, and the installed package exposes `/usr/bin/aio-pac-manager` plus a validated desktop/AppStream/icon entry. Uninstalling the manager leaves the library, installed copies and exported launchers intact; reinstalling the same candidate opens the retained row, reconciles it with **Check** and still launches and removes it.

## Accessibility and visual validation

- Native controls and landmarks first. Use real button/link/checkbox semantics, visible labels, `aria-expanded` on disclosure, `aria-busy` on updates and correctly labeled progress. Decorative icons have empty alternatives; informative ones have equivalent text. Do not repeat the same app name in screen-reader output.
- Every drag goal has a keyboard path. Tab order follows visual order; Enter activates the focused action, Escape dismisses a modal, focus returns to its opener, and no keyboard trap remains. In a destructive dialog focus the safe option first. Announce a changed stage once, not every byte.
- Target WCAG 2.2 AA: normal text contrast ≥4.5:1, large text and necessary non-text controls ≥3:1, visible focus, at least 24×24 CSS px hit areas with 36 px preferred. Check light/dark/high contrast, 100/150/200% scaling, reduced motion, long translations, RTL text, IME input, keyboard-only and Orca.
- Validate the accessibility tree and screenshots on actual WebKitGTK. Include empty/loading/error/stale, many results, long filenames, duplicate display names, multiple copies and interrupted operations. A status toast never replaces a persistent actionable error.
