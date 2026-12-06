# Weave Launcher

The official desktop launcher for [Weave](https://github.com/Weave-ml/weave-loader),
a Minecraft mod loader that runs Fabric and NeoForge mods on one NeoForge host.
Built with Tauri 2 (Rust) and React 18 + Vite + Tailwind.

## Status

The launcher is a full desktop app, ported from the author's private launcher and
rebranded for Weave. It can create profiles, install Minecraft and loaders, launch
the game, manage mods and import/export packs.

**Weave profiles currently install NeoForge 21.1.x for Minecraft 1.21.1**, the
loader's host platform. Modrinth/CurseForge resolution for a Weave profile uses
NeoForge builds. Fabric mods do not run yet: the Fabric runtime, remapping and
Mixin layer are milestone M2 in `weave-loader`.

No presets are bundled. Create your own, or import a pack or preset file.

## Features

- Profiles for **Weave**, Fabric, NeoForge and Vanilla, with per-profile memory,
  JVM arguments, Java path and game directory.
- Modrinth and CurseForge browsing, version picking, dependency installation and
  update checks; local jar scanning and metadata/preflight checks.
- Offline accounts and Microsoft device-code sign-in, skins and capes.
- Servers, playtime stats, instance manager, live log windows and crash
  diagnosis.
- Pack import/export: `.weave`, `.mrpack`, `.noriskpack`, CurseForge `.zip` and
  single-file `.json` presets.
- Automatic Temurin Java provisioning when the required runtime is missing.
- Optional Discord presence and a local MCP server for agent tooling.

## Development

```bash
bun install
bun run dev          # frontend only, http://127.0.0.1:1420
bun run tauri dev    # full desktop app
bun run build        # typecheck + frontend bundle
bun run tauri build  # distributable bundles
```

Rust checks on a low-spec machine:

```bash
cd src-tauri
CARGO_BUILD_JOBS=2 cargo check
```

Do not run a full `tauri build` and a Gradle build at the same time.

## Data

- Linux data directory: `~/.local/share/weave-launcher`
- Override with `WEAVE_LAUNCHER_DATA=/path`
- Instances live in `<data>/instances/<profile-folder>`

## Layout

| Path | What it is |
| --- | --- |
| `src/` | React UI, pages, components, store and API bindings |
| `src-tauri/src/` | Rust backend: install, launch, auth, mods, packs, MCP |
| `src-tauri/tauri.conf.json` | Window, bundle and identifier configuration |
| `PROGRESS.md` | Current state and next steps (handoff notes) |
| `AGENTS.md` | Repository guide for coding agents |

## License

MIT. See `LICENSE` and `THIRD_PARTY.md`.
