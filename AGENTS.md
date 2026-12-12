# Laravel for Rust Application

This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.

## AIO PAC Manager — session handoff

- Read [AGENT_CONTEXT.md](AGENT_CONTEXT.md) first, then [project_requirements.md](project_requirements.md) and the active card in the [delivery plan](docs/plan/README.md). Use that card's section links to limit context.
- Work on **one card at a time**. Before advancing, record its required checks, real desktop results where applicable, and evidence in [the ledger](docs/plan/evidence.md). A failed, missing or simulated-only required result blocks advancement.
- Update `AGENT_CONTEXT.md` as decisions, scope, progress, checks or blockers change and before each handoff, including unfinished work. Keep it short; put durable design changes in the relevant plan section and append their rationale to the decision record. Distinguish proposed, implemented and verified behavior.

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — SQL migrations.
- `resources/js/pages/` — Inertia React page components.
- `tests/` — Feature and direct component tests (`#[laravel::test]`).
- `src/bin/desktop.rs` — Tauri v2 desktop entry point; `tauri.conf.json`, `capabilities/`, and `icons/` configure the native shell.
- `crates/laravel-rust-tauri` — vendored `laravel-rust-tauri` crate (see its `VENDORED.md`); it makes the same handlers run inside a native window.

## Desktop (Tauri)

The app is one codebase with two entry points: `src/main.rs` runs a normal web
server, `src/bin/desktop.rs` runs the same routes in a native Tauri v2 window
(OS WebView, SQLite in the app-data directory, tray + menu bar). Native features
are injected with `Inject<Tauri>` in handlers and covered in tests with
`TauriFake`. Run `cargo run --bin desktop` for the native app and
`laravel dev` for the browser workflow.

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Run the native desktop app: `cargo run --bin desktop` (or `npm run desktop`)
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Typecheck frontend: `npm run types:check`
- Lint/format frontend: `npm run check` / `npm run check:fix`
- Build frontend assets: `npm run build` (or `npm run build:ssr` for SSR). The desktop binary serves the built `public/build` assets, so rebuild them after frontend changes.

Non-interactive shells (agents, scripts) do not read `~/.bashrc`. If `cargo`, `node`, or
`laravel` is not found, export the toolchain first:

```sh
export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"
```

Framework docs for the pinned `laravel-rust` version:
`node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs` (needs `rustc`/`cargo` on `PATH`).

## Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
