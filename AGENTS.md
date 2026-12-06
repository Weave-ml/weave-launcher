# AGENTS.md — weave-launcher

Read `PROGRESS.md` first, then the loader's `docs/PROGRESS.md` for the state of
the mod loader this launcher installs.

## Constraints

- The user's machine is low-spec (8 cores, 15 GB RAM, <4 GB free). Do not run
  multiple heavy builds, do not install Electron/Rust toolchains without asking,
  and keep installs/test instances in `/tmp`.
- The server must stay loopback-only. Never bind `0.0.0.0`.
- Never store account tokens in the browser or in logs.
- Do not bundle Minecraft, assets or mods. Download from official sources.

## Layout

- `server/` — Node/TypeScript, CommonJS output in `dist-server/`.
- `src/` — React UI, built by Vite into `dist/`.
- `shared/types.ts` — types used by both.
- `server/engine.ts` — pure logic; put testable rules here, not in routes.

## Commands

```bash
npm install
npm run build      # tsc server + vite UI
npm start          # 127.0.0.1:8787
npm test           # vitest
npm run typecheck
```

`npm run dev:server` (tsx) and `npm run dev:ui` (Vite) are available, but there is
no Vite API proxy; build + start is the reliable path.

## Conventions

- Keep `engine.ts` free of I/O so it stays unit-testable.
- Downloads always verify SHA-1 when a hash is known.
- Bound concurrency (4 for libraries, 8 for assets).
- Update `PROGRESS.md` after a session.
