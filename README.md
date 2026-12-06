# Weave Launcher

The official launcher for [Weave](https://github.com/Weave-ml/weave-loader).

Weave runs Fabric and NeoForge mods in one Minecraft instance. This launcher
installs that instance, keeps it updated, shows what is inside it, and starts the
game.

> **Status: early development.** Installing Minecraft + NeoForge works. Launching
> Minecraft is implemented but has not been played through in this environment.
> Fabric mods are detected but not loaded yet (loader milestone M2).

## What it does

- Installs Minecraft 1.21.1 + NeoForge (latest for the series, pinned) into
  `~/.weave/instances/main`.
- Runs NeoForge's official headless installer; no manual steps.
- Downloads libraries and the client jar with SHA-1 verification, bounded
  concurrency, and a resumable cache.
- Extracts natives and can download the asset index/objects.
- Scans `mods/` and reads both `fabric.mod.json` and `neoforge.mods.toml`.
- Shows ecosystem badges, duplicate ids, missing Fabric API and side warnings.
- Streams install and game logs with a progress bar.
- Enforces a memory cap (default 2 GB, never above half of system RAM).
- Works offline; Microsoft sign-in is prepared but blocked on Mojang app approval
  (see `docs/AUTH.md` in this repo).

## Run it

```bash
npm install
npm run build
npm start
# open http://127.0.0.1:8787
```

The server binds to loopback only and serves the built UI. It never listens on a
public interface.

For development:

```bash
npm run dev:ui      # Vite on 127.0.0.1:5173
npm run dev:server  # tsx watch, server on 127.0.0.1:8787
```

The Vite dev server does not proxy `/api` yet; use `npm run build && npm start`
for a complete local run.

## How it is built

```
server/          Node + TypeScript
  config.ts      paths, settings, system info
  java.ts        runtime detection (Java 21+)
  mojang.ts      version manifest, version JSON, downloads, hashing
  neoforge.ts    Maven metadata, installer download/run
  install.ts     install pipeline
  launch.ts      command build + spawn + log streaming
  mods.ts        jar scanning and classification
  engine.ts      pure rules/merge/arguments logic (unit tested)
  index.ts       loopback HTTP server + API
src/             React UI
shared/types.ts  types shared by server and UI
```

The UI talks to the server over a small JSON API (`/api/state`, `/api/install`,
`/api/launch`, `/api/mods`, `/api/settings`, `/api/job`). The server is the only
process with filesystem and process access.

## Security

- Loopback only (`127.0.0.1`), no CORS, same-origin check on POST.
- No telemetry.
- Tokens (when Microsoft auth lands) will stay in the main process, never in
  `localStorage`.
- Mods are arbitrary code; the launcher warns but cannot sandbox them.

## Roadmap

- Finish launch verification and crash reporting.
- Modrinth mod browser and dependency install (open API).
- Pack import/export (`.mrpack`).
- Desktop shell and auto-update.
- Microsoft device-code sign-in once the Azure app is approved.

## License

MIT. Third-party components are listed in [THIRD_PARTY.md](THIRD_PARTY.md).
Weave ships no Minecraft assets or mods; everything is downloaded from official
sources.
