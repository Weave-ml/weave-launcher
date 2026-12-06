# Weave Launcher — progress

Last updated: 2026-12-06

## Current state

The launcher is the author's Tauri 2 desktop launcher (Rust backend + React 18
UI), ported into this repository and rebranded for Weave. The earlier Node/React
prototype was removed; its install/launch logic lives in `weave-loader`.

### Done

- Source ported from the private `aragasus-launcher` repository (same author).
- Rebranded: product/binary `Weave Launcher` / `weave-launcher`, identifier
  `ml.weave.launcher`, data directory `~/.local/share/weave-launcher`,
  `WEAVE_LAUNCHER_DATA` override, `.weave` pack format, `weavepack.json`
  manifest, quarantine `.weave-quarantine`.
- Generated a placeholder Weave icon set (dark tile, teal W); replace with the
  final project artwork when ready.
- **Default presets removed.** No `presets.seed.json`, no seeding code, no
  `resolve-presets` script. Any `source: "seed"` presets left in an older
  `launcher.json` are dropped on load. User-created and imported presets work.
- **`weave` loader added** to profile creation, preset editing, profile groups,
  MCP schemas and labels. A Weave profile installs NeoForge 21.1.x (the loader
  host) and both Fabric and NeoForge builds from Modrinth/CurseForge.
- **Fabric bridge** (`bridge.rs`): Weave profiles download Sinytra Connector
  (MIT) and Forgified Fabric API (Apache-2.0) from Modrinth, verify SHA-1 and
  record them in `weave/bridge.json`. No bridge code is bundled.
- Crash dialog now routes users to the Weave issue tracker and away from mod
  authors; the copied report includes the same notice.
- Nothing references the old launcher name in source; `Cargo.lock`/`bun.lock`
  root package names updated.

### Verified

- `bun run build` (tsc + Vite) and `cargo check --tests` with
  `CARGO_BUILD_JOBS=2`.
- Loader-side server test (shared pipeline): NeoForge 21.1.268 server loaded
  Connector + FFAPI, a trivial Fabric entrypoint and Comforts (Fabric, with
  Cardinal Components), reached `Done (4.300s)` and generated a world.

### Not verified

- Full `tauri build` / running the desktop app.
- A real game launch (still no Minecraft account or runtime).
- Client-side Weave launch with Fabric mods; only the server path was observed.

## Next

1. Run the desktop app and smoke-test: create a Weave 1.21.1 profile, install,
   launch, open Mods and Presets.
2. Replace the placeholder icon with the final Weave artwork.
3. Smoke-test a Weave profile client-side: install, launch, join a server.
   Replace the bridge with `weave-runtime` when the clean-room runtime lands.
4. Add a CI job for `bun run build` + `cargo check` (Linux only, no bundling).

## Notes / gotchas

- NeoForge requires `launcher_profiles.json` in the data root; the installer
  writes it.
- The game jar for a loader profile must be named after the loader version
  (`versions/<id>/<id>.jar`) because NeoForge's `-DignoreList` ignores that name.
- Total memory offered to the game is capped at physical RAM minus 2 GB.
- Microsoft sign-in uses the Live device-code endpoints; keep the account code
  out of logs.
