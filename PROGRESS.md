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
  host) and resolves Modrinth/CurseForge builds as NeoForge until the Fabric
  runtime exists.
- Nothing references the old launcher name in source; `Cargo.lock`/`bun.lock`
  root package names updated.

### Verified

- (pending this session) `bun run build` and `cargo check`.

### Not verified

- Full `tauri build` / running the desktop app.
- A real game launch (still no Minecraft account or runtime).
- Weave runtime loading Fabric mods — blocked on `weave-loader` M2.

## Next

1. Run the desktop app and smoke-test: create a Weave 1.21.1 profile, install,
   launch, open Mods and Presets.
2. Replace the placeholder icon with the final Weave artwork.
3. Point Weave profiles at the `weave-runtime` jar once M2 lands, and switch mod
   resolution to accept Fabric builds on Weave profiles.
4. Add a CI job for `bun run build` + `cargo check` (Linux only, no bundling).

## Notes / gotchas

- NeoForge requires `launcher_profiles.json` in the data root; the installer
  writes it.
- The game jar for a loader profile must be named after the loader version
  (`versions/<id>/<id>.jar`) because NeoForge's `-DignoreList` ignores that name.
- Total memory offered to the game is capped at physical RAM minus 2 GB.
- Microsoft sign-in uses the Live device-code endpoints; keep the account code
  out of logs.
