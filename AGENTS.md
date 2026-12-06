# Weave Launcher — agent guide

Desktop Minecraft launcher for Weave. Tauri 2 (Rust) backend, React 18 + Vite +
Tailwind frontend. MIT.

## Commands

```bash
bun install
bun run build        # tsc --noEmit + vite build
bun run tauri dev    # desktop app (starts Vite on 127.0.0.1:1420)
cd src-tauri && CARGO_BUILD_JOBS=2 cargo check
```

The user's machine is low-spec and freezes under load:

- never run `tauri build` and Gradle at the same time;
- cap Cargo at `CARGO_BUILD_JOBS=2`; reuse `CARGO_TARGET_DIR` when possible;
- do not scan or `du` `src-tauri/target` (multiple GB);
- no file watchers or background servers left running.

## Layout

| Path | Contents |
| --- | --- |
| `src/pages/` | Play, Profiles, ProfileDetail, Presets, Mods, Skins, Servers, Settings |
| `src/components/` | AppShell, dialogs, pickers, ProfileIcon |
| `src/store.ts`, `src/api.ts` | Zustand state and typed Tauri command wrappers |
| `src-tauri/src/lib.rs` | Command surface, install/launch orchestration, preflight |
| `src-tauri/src/mc/` | Vanilla/NeoForge/Fabric install and launch |
| `src-tauri/src/{modrinth,curseforge,packs,auth,store,mcp}.rs` | Backends |

## Loader model

`profile.loader` is one of `vanilla`, `fabric`, `neoforge`, `weave`.

- `weave` installs and launches exactly like `neoforge` for now (Minecraft
  1.21.1 + NeoForge 21.1.x). `modrinth::effective_loader` and
  `curseforge::loader_type` map `weave` to NeoForge so mod resolution works.
- Fabric runtime support is a loader-repo milestone; do not claim Fabric mods run
  until `weave-runtime` is wired in.

## Presets

No presets ship with the launcher. `store.rs` drops presets whose `source` is
`seed` on load. Preset create/edit/import/export stays functional; do not
reintroduce a seed file or seeding code.

## Data

`~/.local/share/weave-launcher` (`WEAVE_LAUNCHER_DATA` overrides). Instances are
`instances/<profile-folder>/`. Never commit instances, logs or downloaded jars.
