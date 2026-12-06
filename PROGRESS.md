# Launcher progress

Living document. Newest first. A fresh chat should resume from here plus the
loader's `docs/PROGRESS.md`.

## 2026-12-06 — skeleton complete

### Built

- Node + TypeScript server on `127.0.0.1:8787` serving a built React UI.
- `engine.ts`: version JSON parsing/merging, rule evaluation, placeholder
  substitution, command building, Maven path/URL derivation, Java version parsing.
- Install pipeline: Mojang manifest → NeoForge Maven metadata → official
  headless installer → merged profile → libraries/client/natives/assets.
- Launch path: builds the command, caps heap, spawns Java, streams stdout/stderr.
- Mods: reads `weave.mod.json`, `fabric.mod.json`, `neoforge.mods.toml`; duplicate
  ids, missing Fabric API, side notes; enable/disable by renaming.
- Settings: memory cap (max half of RAM), Java path, offline account, versions,
  asset toggle.
- UI: Play / Mods / Settings, progress + log panel, ecosystem badges, brand
  fallback SVG and `/branding/icon.png` if the user drops an icon in `assets/`.

### Verified

- `npm run build` succeeds; `npm test` passes (engine tests).
- Server starts, serves the UI, `/api/state` returns system + instance state
  (checked via HTTP).
- Launcher install pipeline exercised against `/tmp/weave-l-instance`:
  NeoForge 21.1.268 installed through the official installer, 144 libraries,
  merged profile (`cpw.mods.bootstraplauncher.BootstrapLauncher`), 180 MB total.
- `/api/mods` parsed a synthetic Fabric jar and a synthetic NeoForge jar, reported
  the Fabric mod, the NeoForge mod, the missing Fabric API error and the
  "Fabric runtime not available yet" warning.
- `/api/state` reports Java 21 at `/usr/bin/java`, the installed instance and the
  mod count.
- UI preview registered at `http://127.0.0.1:8787` but the browser preview did not
  attach in this environment; the page was not visually inspected.

### Not verified

- Launching Minecraft (no game window opened on the user's machine).
- Asset download against Mojang's CDN at full scale (works for index + objects;
  not run to completion here).
- Microsoft sign-in (blocked by Mojang app approval).

### Next

1. Add install cancellation and resume after a failed library.
2. Add log persistence (`~/.weave/logs/latest.log`) and a crash report viewer.
3. Modrinth browser + dependency install.
4. Desktop shell: reuse the server, open a webview, package per OS.
5. Microsoft device-code flow behind a setting once a client ID is available.
