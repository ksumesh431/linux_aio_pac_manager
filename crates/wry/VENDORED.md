# Vendored Wry 0.58.2

This is the source and build metadata of the `wry` 0.58.2 crates.io release,
dual-licensed Apache-2.0 / MIT. The lockfile now uses this local copy of the
same dependency already used by Tauri.

The only source change is in `src/webkitgtk/web_context.rs`: the normal Linux
context uses WebKitGTK's [memory pressure settings](https://webkitgtk.org/reference/webkit2gtk/stable/struct.MemoryPressureSettings.html)
to release reclaimable memory at 150 MiB and apply stricter reclamation at
201 MiB, checking existing memory telemetry every ten seconds. The context
never kills the web process for crossing these thresholds. These thresholds
are based on WebKit's resident footprint and are independent of the app's
X05 process-tree PSS budget.

The property is construct-only. Tauri's platform-webview callback runs after
Wry constructs this context. Drop the patch when the upstream stack can pass
context settings before construction; rerun the idle, startup, search and
cycle budgets when updating Wry or changing this policy.
